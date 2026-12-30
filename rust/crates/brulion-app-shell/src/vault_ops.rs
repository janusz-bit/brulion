//! Vault lifecycle, folder tree projection, page CRUD helpers, favorites, properties,
//! backlinks, and unlinked mentions backed by `brulion-vault`, `brulion-index`,
//! `brulion-markdown`, and `brulion-notebook`.

use std::collections::{BTreeMap, HashMap, HashSet};

use brulion_dates::{Date, clock_time, format_date_short};
use brulion_index::VaultIndex;
use brulion_markdown::{
    PropertyEditStatus, PropertySource, PropertyType, TaskStatus, Value as MdValue,
    fixed_property_type, is_encrypted_note_path, journal_date_from_path, parse_number_input,
    parse_property_type, property_type_name, read_page_properties, remove_page_property,
    resolve_note_mode, set_page_property,
};
use brulion_notebook::{FAVORITE_PREFIX, dialect_config, follow_events};
use brulion_qtjson::Value as QtJsonValue;
use brulion_text::compare_names;
use brulion_util::paths;
use brulion_vault::Vault;
use brulion_vault::config::VaultConfig;
use jiff::tz::TimeZone;

use crate::editor::PageEditorSession;
use crate::lifecycle::VaultStatsCache;
use crate::protocol::{
    BacklinkItem, NoteMode, PageBacklinksResult, PageDetail, PageProperty, PageSetPropertyParams,
    RpcError, SystemFolderKind, TreeFileKind, TreeFolder, TreeListResult, TreePageRef, UiLanguage,
};
use crate::security::note_display_title;

/// Shared read-only view parameters passed to domain query builders.
#[derive(Debug, Clone)]
pub struct ViewContext {
    pub today: Date,
    pub tz: TimeZone,
    pub language: UiLanguage,
}

struct FolderGroup {
    name: String,
    system_kind: Option<SystemFolderKind>,
    pages: Vec<TreePageRef>,
}

/// Derive a clean human display name for a vault path (e.g. `"/notes/Brulion"` -> `"Brulion"`).
pub fn vault_display_name(path: &str) -> String {
    let trimmed = path.trim().trim_end_matches(['/', '\\']);
    let name = trimmed.rsplit(['/', '\\']).next().unwrap_or("").trim();
    if name.is_empty() {
        "Brulion".to_string()
    } else {
        name.to_string()
    }
}

/// Apply all pending [`Vault`] events to [`VaultIndex`] so links, tasks, tags, journals, and
/// full-text search stay strictly synchronized after every vault mutation.
pub fn sync_vault_events(vault: &mut Vault, index: &mut VaultIndex) {
    let events = vault.take_events();
    let _ = follow_events(vault, index, events);
}

/// Apply all pending [`Vault`] events to [`VaultIndex`] and record non-indexed Markdown / config
/// changes into [`VaultStatsCache`] so incremental vault word/character totals stay exact.
/// `true` when the events report that a sync or another program changed an agents' thread
/// (`crate::agent_threads::events_change_threads`).
pub fn sync_vault_events_with_stats(
    vault: &mut Vault,
    index: &mut VaultIndex,
    stats_cache: &mut VaultStatsCache,
) -> bool {
    let events = vault.take_events();
    let threads_changed = crate::agent_threads::events_change_threads(&events);
    stats_cache.note_vault_events(&events);
    let _ = follow_events(vault, index, events);
    threads_changed
}

/// Persist one page's favorite flag into `vault.store()`.
pub fn save_favorite(vault: &mut Vault, page_id: &str, favorite: bool) {
    let key = format!("{FAVORITE_PREFIX}{page_id}");
    if favorite {
        vault.store().set(&key, QtJsonValue::Bool(true));
    } else {
        vault.store().remove(&key);
    }
}

/// Validate that a relative folder name or path does not attempt path traversal or use an
/// absolute path prefix.
pub fn validate_relative_folder_input(raw: &str) -> Result<(), RpcError> {
    let trimmed = raw.trim();
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(RpcError::invalid_params(
            "Folder path must be relative to the vault root",
        ));
    }
    let unified = trimmed.replace('\\', "/");
    if unified.split('/').any(|seg| seg.trim() == "..") {
        return Err(RpcError::invalid_params(
            "Folder path cannot contain '..' segments",
        ));
    }
    Ok(())
}

/// Resolve a protocol `folderId` (as returned by `tree.list`, or aliases like `""`, `"root"`,
/// `"pages"`, `"folder-pages"`, `"folder:Projects"`) into a normalized vault-relative folder path
/// (`""` means the vault root).
pub fn resolve_folder_path(raw: &str, config: &VaultConfig) -> Result<String, RpcError> {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix("folder:").unwrap_or(trimmed).trim();
    if stripped.is_empty()
        || stripped == "root"
        || stripped == "pages"
        || stripped == "folder-pages"
    {
        return Ok(String::new());
    }
    if stripped == "folder-journals" {
        return Ok(paths::normalize(&config.journals_folder));
    }
    if stripped == "folder-templates" {
        return Ok(paths::normalize(&config.templates_folder));
    }
    validate_relative_folder_input(stripped)?;
    Ok(paths::normalize(stripped))
}

/// Map a protocol `folderId` passed to `page.create` to the folder argument expected by
/// `brulion_notebook::create_page`.
pub fn resolve_create_folder(folder_id: Option<&str>, config: &VaultConfig) -> Option<String> {
    let raw = folder_id?.trim();
    let stripped = raw.strip_prefix("folder:").unwrap_or(raw).trim();
    if stripped.is_empty()
        || stripped == "root"
        || stripped == "pages"
        || stripped == "folder-pages"
    {
        return None;
    }
    if stripped == "folder-journals" {
        return Some(config.journals_folder.clone());
    }
    if stripped == "folder-templates" {
        return Some(config.templates_folder.clone());
    }
    let norm = paths::normalize(stripped);
    if norm.is_empty() { None } else { Some(norm) }
}

/// Return `(folder_id, localized_folder_name, system_kind)` for a normalized vault path.
pub fn folder_meta_for_path(
    path: &str,
    config: &VaultConfig,
    language: UiLanguage,
) -> (String, String, Option<SystemFolderKind>) {
    let dir = paths::dirname(path);
    let journals = paths::normalize(&config.journals_folder);
    let templates = paths::normalize(&config.templates_folder);

    if !journals.is_empty() && same_folder_or_child(dir, &journals) {
        return (
            journals,
            localized_folder_label(SystemFolderKind::Journals, language).to_string(),
            Some(SystemFolderKind::Journals),
        );
    }
    if !templates.is_empty() && same_folder_or_child(dir, &templates) {
        return (
            templates,
            localized_folder_label(SystemFolderKind::Templates, language).to_string(),
            Some(SystemFolderKind::Templates),
        );
    }
    if dir.is_empty() {
        return (
            "pages".to_string(),
            localized_folder_label(SystemFolderKind::Pages, language).to_string(),
            Some(SystemFolderKind::Pages),
        );
    }
    (dir.to_string(), dir.to_string(), None)
}

/// Format a file's modification timestamp (ms since epoch) as a short human label.
pub fn format_updated_at(
    mtime_ms: i64,
    today: Date,
    tz: &TimeZone,
    language: UiLanguage,
) -> String {
    let Some(local_dt) = brulion_vault::fs::local_time(mtime_ms, tz) else {
        return String::new();
    };
    if local_dt.date() == today {
        clock_time(local_dt.time())
    } else {
        format_date_short(
            local_dt.date(),
            language.to_dates_locale(),
            Some(i32::from(today.year())),
        )
    }
}

/// Classify a vault-relative file path for the sidebar tree (`None` for ordinary `.md` / `.mdenc` notes).
pub fn classify_tree_file_kind(path: &str) -> Option<TreeFileKind> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".excalidraw.md") {
        Some(TreeFileKind::Excalidraw)
    } else if lower.ends_with(".canvas") {
        Some(TreeFileKind::Canvas)
    } else if lower.ends_with(".base") {
        Some(TreeFileKind::Base)
    } else if lower.ends_with(".pdf") {
        Some(TreeFileKind::Pdf)
    } else if paths::is_markdown(path) || is_encrypted_note_path(path) {
        None
    } else {
        Some(TreeFileKind::Attachment)
    }
}

fn is_hidden_vault_path(path: &str) -> bool {
    paths::is_ignored(path) || path.split('/').any(|seg| seg.starts_with('.'))
}

/// Build the full sidebar tree (`tree.list`) from `Vault` + `VaultIndex`. When
/// `show_all_file_types` is `true`, non-hidden `.canvas`, `.base`, `.pdf`, `.excalidraw.md`, and
/// attachment files are included inside their real folders (still strictly skipping `.brulion/`,
/// `.git/`, `.trash/`, and dot-prefixed hidden entries).
pub fn build_tree_with_options(
    vault: &Vault,
    index: &VaultIndex,
    favorites: &HashSet<String>,
    ctx: &ViewContext,
    show_all_file_types: bool,
) -> TreeListResult {
    let today = ctx.today;
    let tz = &ctx.tz;
    let language = ctx.language;
    let config = vault.config();
    let dialect = dialect_config(config);

    // Count open and overdue tasks per page from the real VaultIndex.
    let mut open_by_page: HashMap<String, usize> = HashMap::new();
    let mut overdue_by_page: HashMap<String, usize> = HashMap::new();
    let mut total_open_tasks = 0usize;
    let mut total_overdue_tasks = 0usize;

    for task_ref in index.tasks().iter() {
        let is_closed = matches!(
            task_ref.task.status,
            TaskStatus::Done | TaskStatus::Cancelled
        );
        if is_closed {
            continue;
        }
        total_open_tasks += 1;
        *open_by_page.entry(task_ref.path.to_string()).or_insert(0) += 1;
        if let Some(due) = task_ref.task.due
            && due.date < today
        {
            total_overdue_tasks += 1;
            *overdue_by_page
                .entry(task_ref.path.to_string())
                .or_insert(0) += 1;
        }
    }

    let mut note_files = vault.markdown_files();
    let mut seen_paths: HashSet<String> = note_files.iter().map(|s| s.path.clone()).collect();
    for stat in vault.files() {
        if is_encrypted_note_path(&stat.path) && seen_paths.insert(stat.path.clone()) {
            note_files.push(stat);
            continue;
        }
        if show_all_file_types
            && !is_hidden_vault_path(&stat.path)
            && seen_paths.insert(stat.path.clone())
        {
            note_files.push(stat);
        }
    }
    let mut grouped: BTreeMap<String, FolderGroup> = BTreeMap::new();
    let mut all_refs_with_mtime: Vec<(i64, TreePageRef)> = Vec::with_capacity(note_files.len());
    let mut favorite_refs: Vec<TreePageRef> = Vec::new();

    for stat in &note_files {
        let is_encrypted = is_encrypted_note_path(&stat.path);
        let is_md = paths::is_markdown(&stat.path);
        let file_kind = classify_tree_file_kind(&stat.path);
        let (folder_id, folder_name, system_kind) =
            folder_meta_for_path(&stat.path, config, language);
        let is_journal =
            is_md && !is_encrypted && journal_date_from_path(&stat.path, &dialect).is_some();
        let title = if is_encrypted {
            note_display_title(&stat.path)
        } else if !is_md {
            paths::basename(&stat.path).to_string()
        } else {
            index
                .note(&stat.path)
                .map(|n| n.title.clone())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| paths::page_title(&stat.path).to_string())
        };
        let is_fav = favorites.contains(&stat.path);
        let page_ref = TreePageRef {
            id: stat.path.clone(),
            title,
            folder_id: folder_id.clone(),
            folder_name: folder_name.clone(),
            favorite: is_fav.then_some(true),
            open_tasks: if is_encrypted || !is_md {
                0
            } else {
                open_by_page.get(&stat.path).copied().unwrap_or(0)
            },
            overdue_tasks: if is_encrypted || !is_md {
                0
            } else {
                overdue_by_page.get(&stat.path).copied().unwrap_or(0)
            },
            updated_at: format_updated_at(stat.mtime, today, tz, language),
            is_journal: is_journal.then_some(true),
            encrypted: is_encrypted.then_some(true),
            file_kind,
        };
        if is_fav {
            favorite_refs.push(page_ref.clone());
        }
        if is_md || is_encrypted {
            all_refs_with_mtime.push((stat.mtime, page_ref.clone()));
        }
        grouped
            .entry(folder_id)
            .or_insert_with(|| FolderGroup {
                name: folder_name,
                system_kind,
                pages: Vec::new(),
            })
            .pages
            .push(page_ref);
    }

    // Include empty user folders explicitly created in the vault, skipping hidden dot-folders,
    // ignored system directories (.brulion/.git/.trash/...), and (when hiding attachments) the
    // attachments directory.
    let attachments = paths::normalize(&config.attachments_folder);
    for dir_stat in vault.folders() {
        let dir = paths::normalize(&dir_stat.path);
        if dir.is_empty()
            || is_hidden_vault_path(&dir)
            || (!show_all_file_types
                && !attachments.is_empty()
                && same_folder_or_child(&dir, &attachments))
        {
            continue;
        }
        let dummy = format!("{dir}/_.md");
        let (folder_id, folder_name, system_kind) = folder_meta_for_path(&dummy, config, language);
        grouped.entry(folder_id).or_insert_with(|| FolderGroup {
            name: folder_name,
            system_kind,
            pages: Vec::new(),
        });
    }

    let mut folders: Vec<TreeFolder> = grouped
        .into_iter()
        .map(|(id, mut group)| {
            if group.system_kind == Some(SystemFolderKind::Journals) {
                group.pages.sort_by(|a, b| b.id.cmp(&a.id));
            } else {
                group
                    .pages
                    .sort_by(|a, b| compare_names(&a.title, &b.title));
            }
            TreeFolder {
                id,
                name: group.name,
                system_kind: group.system_kind,
                page_count: group.pages.len(),
                pages: group.pages,
            }
        })
        .collect();

    folders.sort_by(|a, b| {
        folder_sort_rank(a.system_kind)
            .cmp(&folder_sort_rank(b.system_kind))
            .then_with(|| compare_names(&a.name, &b.name))
    });

    favorite_refs.sort_by(|a, b| compare_names(&a.title, &b.title));
    all_refs_with_mtime.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| compare_names(&a.1.title, &b.1.title))
    });
    let recent: Vec<TreePageRef> = all_refs_with_mtime
        .into_iter()
        .take(8)
        .map(|(_, r)| r)
        .collect();

    TreeListResult {
        folders,
        favorites: favorite_refs,
        recent,
        total_pages: note_files.len(),
        open_tasks: total_open_tasks,
        overdue_tasks: total_overdue_tasks,
    }
}

/// Build a full [`PageDetail`] snapshot for a vault page: `content` is its file's text, or what a
/// journal day without a note starts with (the caller then marks it `unwritten`).
pub fn build_page_detail(
    vault: &mut Vault,
    index: &VaultIndex,
    session: &PageEditorSession,
    page_id: &str,
    content: &str,
    favorites: &HashSet<String>,
    ctx: &ViewContext,
) -> PageDetail {
    let today = ctx.today;
    let tz = &ctx.tz;
    let language = ctx.language;
    let config = vault.config().clone();
    let dialect = dialect_config(&config);
    let is_journal = journal_date_from_path(page_id, &dialect).is_some();
    let resolved_mode = resolve_note_mode(content, is_journal, &dialect);
    let mode: NoteMode = resolved_mode.mode.into();

    let (folder_id, folder_name, _) = folder_meta_for_path(page_id, &config, language);
    let parsed = index.note(page_id);
    let title = parsed
        .map(|n| n.title.clone())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| paths::page_title(page_id).to_string());
    let tags = parsed.map(|n| n.tags.clone()).unwrap_or_default();
    let mtime = vault.stat(page_id).map_or(0, |s| s.mtime);
    let updated_at = format_updated_at(mtime, today, tz, language);
    let properties = page_properties_of(content);
    let blocks = session.to_editor_blocks(parsed, today, language);

    PageDetail {
        id: page_id.to_string(),
        title,
        folder_id,
        folder_name,
        mode,
        favorite: favorites.contains(page_id),
        updated_at,
        properties,
        tags,
        blocks,
        content: content.to_string(),
        encrypted: None,
        unlocked: None,
        encryption_hint: None,
        unwritten: None,
        existing: None,
        vault_path: Some(vault.root_path().to_string()),
    }
}

/// Build a locked [`PageDetail`] stub for an `.mdenc` note without leaking raw ciphertext.
pub fn build_locked_encrypted_page_detail(
    vault: &mut Vault,
    page_id: &str,
    hint: &str,
    favorites: &HashSet<String>,
    ctx: &ViewContext,
) -> PageDetail {
    let config = vault.config().clone();
    let (folder_id, folder_name, _) = folder_meta_for_path(page_id, &config, ctx.language);
    let mtime = vault.stat(page_id).map_or(0, |s| s.mtime);
    let updated_at = format_updated_at(mtime, ctx.today, &ctx.tz, ctx.language);
    let clean_hint = hint.trim();
    PageDetail {
        id: page_id.to_string(),
        title: note_display_title(page_id),
        folder_id,
        folder_name,
        mode: NoteMode::Document,
        favorite: favorites.contains(page_id),
        updated_at,
        properties: Vec::new(),
        tags: Vec::new(),
        blocks: Vec::new(),
        content: String::new(),
        encrypted: Some(true),
        unlocked: Some(false),
        encryption_hint: (!clean_hint.is_empty()).then(|| clean_hint.to_string()),
        unwritten: None,
        existing: None,
        vault_path: Some(vault.root_path().to_string()),
    }
}

/// Build an unlocked [`PageDetail`] snapshot from in-memory decrypted `.mdenc` markdown.
#[allow(clippy::too_many_arguments)]
pub fn build_unlocked_encrypted_page_detail(
    vault: &mut Vault,
    session: &PageEditorSession,
    page_id: &str,
    decrypted_content: &str,
    hint: &str,
    favorites: &HashSet<String>,
    ctx: &ViewContext,
) -> PageDetail {
    let config = vault.config().clone();
    let dialect = dialect_config(&config);
    let mode: NoteMode = resolve_note_mode(decrypted_content, false, &dialect)
        .mode
        .into();
    let (folder_id, folder_name, _) = folder_meta_for_path(page_id, &config, ctx.language);
    let mtime = vault.stat(page_id).map_or(0, |s| s.mtime);
    let updated_at = format_updated_at(mtime, ctx.today, &ctx.tz, ctx.language);
    let properties = page_properties_of(decrypted_content);
    let blocks = session.to_editor_blocks(None, ctx.today, ctx.language);
    let mut tags: Vec<String> = Vec::new();
    for block in &blocks {
        if let Some(block_tags) = &block.tags {
            for tag in block_tags {
                if !tags.contains(tag) {
                    tags.push(tag.clone());
                }
            }
        }
    }
    let clean_hint = hint.trim();
    PageDetail {
        id: page_id.to_string(),
        title: note_display_title(page_id),
        folder_id,
        folder_name,
        mode,
        favorite: favorites.contains(page_id),
        updated_at,
        properties,
        tags,
        blocks,
        content: decrypted_content.to_string(),
        encrypted: Some(true),
        unlocked: Some(true),
        encryption_hint: (!clean_hint.is_empty()).then(|| clean_hint.to_string()),
        unwritten: None,
        existing: None,
        vault_path: Some(vault.root_path().to_string()),
    }
}

/// Build linked backlinks and unlinked plain-text mentions for `page_id` from `VaultIndex`.
pub fn build_backlinks(
    vault: &mut Vault,
    index: &VaultIndex,
    sessions: &mut HashMap<String, PageEditorSession>,
    page_id: &str,
    ctx: &ViewContext,
) -> PageBacklinksResult {
    let today = ctx.today;
    let tz = &ctx.tz;
    let language = ctx.language;
    let mut linked = Vec::new();
    for bl in index.backlinks(page_id) {
        let src_path = bl.path.as_ref();
        let src_note = index.note(src_path);
        let page_title = src_note
            .map(|n| n.title.clone())
            .unwrap_or_else(|| paths::page_title(src_path).to_string());
        let line = bl.link.line;
        let snippet = src_note
            .and_then(|n| bl.block.and_then(|idx| n.blocks.get(idx)))
            .map(|b| b.text.to_string())
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| {
                index
                    .content(src_path)
                    .and_then(|c| c.lines().nth(line).map(str::to_owned))
                    .unwrap_or_default()
            });
        let block_id = block_id_for_source_line(vault, sessions, src_path, line);
        let mtime = vault.stat(src_path).map_or(0, |s| s.mtime);
        linked.push(BacklinkItem {
            page_id: src_path.to_string(),
            page_title,
            block_id,
            snippet,
            updated_at: format_updated_at(mtime, today, tz, language),
        });
    }

    let mut unlinked = Vec::new();
    for u in index.unlinked_references(page_id) {
        let src_path = u.path.as_ref();
        let page_title = index
            .note(src_path)
            .map(|n| n.title.clone())
            .unwrap_or_else(|| paths::page_title(src_path).to_string());
        let block_id = block_id_for_source_line(vault, sessions, src_path, u.line);
        let mtime = vault.stat(src_path).map_or(0, |s| s.mtime);
        unlinked.push(BacklinkItem {
            page_id: src_path.to_string(),
            page_title,
            block_id,
            snippet: u.excerpt,
            updated_at: format_updated_at(mtime, today, tz, language),
        });
    }

    let mut outgoing = Vec::new();
    let mut outgoing_unlinked = Vec::new();
    let mut seen_out = HashSet::new();
    let mut seen_out_missing = HashSet::new();
    let source_content = index.content(page_id);
    for out in index.outgoing_links(page_id) {
        let line = out.link.line;
        let snippet = source_content
            .as_ref()
            .and_then(|c| c.lines().nth(line).map(str::to_owned))
            .unwrap_or_else(|| out.link.target.clone());
        let block_id = block_id_for_source_line(vault, sessions, page_id, line);
        if let Some(target_arc) = out.target.as_ref().filter(|t| !t.is_empty()) {
            let target_path = target_arc.as_ref();
            if seen_out.insert(target_path.to_string()) {
                let target_title = index
                    .note(target_path)
                    .map(|n| n.title.clone())
                    .unwrap_or_else(|| paths::page_title(target_path).to_string());
                let mtime = vault.stat(target_path).map_or(0, |s| s.mtime);
                outgoing.push(BacklinkItem {
                    page_id: target_path.to_string(),
                    page_title: target_title,
                    block_id,
                    snippet,
                    updated_at: format_updated_at(mtime, today, tz, language),
                });
            }
        } else {
            let raw_target = out.link.target.trim();
            if !raw_target.is_empty() && seen_out_missing.insert(raw_target.to_lowercase()) {
                outgoing_unlinked.push(BacklinkItem {
                    page_id: raw_target.to_string(),
                    page_title: raw_target.to_string(),
                    block_id,
                    snippet,
                    updated_at: String::new(),
                });
            }
        }
    }

    PageBacklinksResult {
        linked,
        unlinked,
        outgoing,
        outgoing_unlinked,
    }
}

/// Read all visible page properties (YAML frontmatter + Logseq leading `key:: value` lines)
/// using `brulion_markdown::read_page_properties`.
pub fn page_properties_of(content: &str) -> Vec<PageProperty> {
    read_page_properties(content)
        .items
        .into_iter()
        .map(|p| {
            let value_type = match p.kind {
                PropertyType::Text => None,
                other => Some(property_type_name(other).to_string()),
            };
            PageProperty {
                key: p.key,
                value: p.text,
                value_type,
            }
        })
        .collect()
}

/// The value of property `key` in Markdown `content`, as [`page_properties_of`] shows it.
fn property_text(content: &str, key: &str) -> Option<String> {
    let existing = read_page_properties(content);
    existing
        .find(PropertySource::Yaml, key)
        .or_else(|| existing.find(PropertySource::Logseq, key))
        .map(|p| p.text.clone())
}

/// Refuses a change of property `key` that was made from the value `base` when the note holds
/// another one by now: neither is put over the other. A value that already is the `wanted` one
/// (for a deletion: a property already gone) is no conflict.
pub fn check_property_base(
    page_id: &str,
    content: &str,
    key: &str,
    base: Option<&str>,
    wanted: Option<&str>,
) -> Result<(), RpcError> {
    let Some(base) = base else {
        return Ok(());
    };
    let key = key.trim();
    let current = property_text(content, key);
    if current.as_deref() == Some(base) || current.as_deref() == wanted {
        return Ok(());
    }
    Err(RpcError::page_conflict(
        page_id,
        content,
        format!("The property '{key}' was changed meanwhile"),
    ))
}

/// Refuses `page.setProperty` when the note does not hold what the caller says it does.
pub fn check_set_property(
    page_id: &str,
    content: &str,
    params: &PageSetPropertyParams,
) -> Result<(), RpcError> {
    let key = params.key.trim();
    if params.only_new && property_text(content, key).is_some() {
        return Err(RpcError::new(
            "exists",
            format!("The note already has a property '{key}'"),
        ));
    }
    let base = params.base_value.as_deref();
    check_property_base(page_id, content, key, base, Some(&params.value))
}

/// Set or add one page property in Markdown `content`, returning `(updated_content, properties)`.
pub fn set_property_in_content(
    content: &str,
    key: &str,
    value: &str,
    value_type: Option<&str>,
) -> Result<(String, Vec<PageProperty>), RpcError> {
    let trimmed_key = key.trim();
    if trimmed_key.is_empty() {
        return Err(RpcError::invalid_params("Property key cannot be empty"));
    }
    let existing = read_page_properties(content);
    let existing_prop = existing
        .find(PropertySource::Yaml, trimmed_key)
        .or_else(|| existing.find(PropertySource::Logseq, trimmed_key));
    let source = existing_prop.map_or_else(|| existing.add_target(), |p| p.source);
    let requested_kind = value_type.and_then(|raw| {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("string") {
            Some(PropertyType::Text)
        } else {
            parse_property_type(trimmed)
        }
    });
    let explicit_kind = requested_kind.is_some();
    let kind = fixed_property_type(trimmed_key)
        .or(requested_kind)
        .or_else(|| existing_prop.map(|p| p.kind))
        .unwrap_or(PropertyType::Text);

    let (md_value, effective_kind) = match kind {
        PropertyType::Tags | PropertyType::Aliases | PropertyType::List => {
            let items: Vec<String> = value
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            (MdValue::StringList(items), kind)
        }
        PropertyType::Checkbox => {
            let lower = value.trim().to_ascii_lowercase();
            if matches!(lower.as_str(), "true" | "1" | "yes" | "on" | "tak") {
                (MdValue::Bool(true), PropertyType::Checkbox)
            } else if explicit_kind
                || matches!(lower.as_str(), "false" | "0" | "no" | "off" | "nie" | "")
            {
                (MdValue::Bool(false), PropertyType::Checkbox)
            } else {
                (MdValue::String(value.to_string()), PropertyType::Text)
            }
        }
        PropertyType::Number => {
            if let Some(num) = parse_number_input(value.trim()) {
                (num, PropertyType::Number)
            } else {
                (MdValue::String(value.to_string()), PropertyType::Text)
            }
        }
        PropertyType::Date => (
            MdValue::String(value.trim().to_string()),
            PropertyType::Date,
        ),
        PropertyType::DateTime => (
            MdValue::String(value.trim().to_string()),
            PropertyType::DateTime,
        ),
        _ => (MdValue::String(value.to_string()), PropertyType::Text),
    };

    let res = set_page_property(content, source, trimmed_key, &md_value, effective_kind);
    match res.status {
        PropertyEditStatus::Changed | PropertyEditStatus::Unchanged => {
            let props = page_properties_of(&res.content);
            Ok((res.content, props))
        }
        other => Err(RpcError::invalid_params(format!(
            "Cannot set property '{trimmed_key}': {}",
            brulion_markdown::property_edit_status_name(other)
        ))),
    }
}

/// Remove one page property from Markdown `content`, returning `(updated_content, properties)`.
pub fn delete_property_in_content(
    content: &str,
    key: &str,
) -> Result<(String, Vec<PageProperty>), RpcError> {
    let trimmed_key = key.trim();
    if trimmed_key.is_empty() {
        return Err(RpcError::invalid_params("Property key cannot be empty"));
    }
    let existing = read_page_properties(content);
    let source = if existing.find(PropertySource::Yaml, trimmed_key).is_some() {
        PropertySource::Yaml
    } else if existing.find(PropertySource::Logseq, trimmed_key).is_some() {
        PropertySource::Logseq
    } else {
        existing.add_target()
    };

    let res = remove_page_property(content, source, trimmed_key);
    match res.status {
        PropertyEditStatus::Changed
        | PropertyEditStatus::Unchanged
        | PropertyEditStatus::NotFound => {
            let props = page_properties_of(&res.content);
            Ok((res.content, props))
        }
        other => Err(RpcError::invalid_params(format!(
            "Cannot delete property '{trimmed_key}': {}",
            brulion_markdown::property_edit_status_name(other)
        ))),
    }
}

fn block_id_for_source_line(
    vault: &mut Vault,
    sessions: &mut HashMap<String, PageEditorSession>,
    path: &str,
    line: usize,
) -> String {
    if let Some(content) = vault.read_text(path) {
        let session = sessions
            .entry(path.to_string())
            .or_insert_with(|| PageEditorSession::from_source(&content));
        session.sync_from_source(&content);
        if let Some(id) = session.block_id_at_line(line) {
            return id;
        }
    }
    format!("line-{line}")
}

fn same_folder_or_child(dir: &str, folder: &str) -> bool {
    if dir.eq_ignore_ascii_case(folder) {
        return true;
    }
    dir.len() > folder.len() + 1
        && dir
            .get(..folder.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(folder))
        && dir.as_bytes().get(folder.len()) == Some(&b'/')
}

fn folder_sort_rank(kind: Option<SystemFolderKind>) -> u8 {
    match kind {
        Some(SystemFolderKind::Journals) => 0,
        Some(SystemFolderKind::Pages) => 1,
        None => 2,
        Some(SystemFolderKind::Templates) => 3,
    }
}

fn localized_folder_label(kind: SystemFolderKind, language: UiLanguage) -> &'static str {
    match (kind, language) {
        (SystemFolderKind::Journals, UiLanguage::Pl) => "Dziennik",
        (SystemFolderKind::Journals, UiLanguage::En) => "Journal",
        (SystemFolderKind::Journals, UiLanguage::De) => "Tagebuch",
        (SystemFolderKind::Pages, UiLanguage::Pl) => "Strony",
        (SystemFolderKind::Pages, UiLanguage::En) => "Pages",
        (SystemFolderKind::Pages, UiLanguage::De) => "Seiten",
        (SystemFolderKind::Templates, UiLanguage::Pl) => "Szablony",
        (SystemFolderKind::Templates, UiLanguage::En) => "Templates",
        (SystemFolderKind::Templates, UiLanguage::De) => "Vorlagen",
    }
}
