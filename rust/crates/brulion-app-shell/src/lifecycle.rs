//! Vault lifecycle (Trash & Restore, Page Version History diff/rollback, Vault Cleanup),
//! Periodic Notes (Weekly/Monthly) & Page Templates, Polish-aware Page & Vault Statistics
//! (`brulion-stats`), and Multi-part QR Code Note Sharing (`brulion-qr`).
//!
//! All file access operates exclusively through [`brulion_vault::Vault`] (over `VaultFs`) and all
//! time queries use the injected [`LifecycleContext`], ensuring 100% deterministic parity across
//! desktop, Android, and WebAssembly (`wasm32`) targets.

use std::collections::{BTreeSet, HashSet};

use brulion_dates::{Date, Now, UiLocale, Weekday, add_days, days_to, iso_date, parse_iso_date};
use brulion_index::VaultIndex;
use brulion_markdown::templates::{TemplateVars, apply_template};
use brulion_markdown::{TaskStatus, find_frontmatter, is_encrypted_note_path};
use brulion_notebook::cleanup::unreferenced_files;
use brulion_notebook::create_page;
use brulion_notebook::periodicnotes::{ensure_periodic_note, periodic_file_for};
use brulion_periodic::{Period, date_from_path, parse_period_phrase, period_label, period_start};
use brulion_qr::{
    MAX_BYTES, MAX_CODES, NoteTextOptions, TextFormat, encode as encode_qr, note_text, split_text,
};
use brulion_stats::{CountOptions, count_markdown, reading_minutes};
use brulion_util::paths;
use brulion_util::unicode::to_lower;
use brulion_vault::config::VaultConfig;
use brulion_vault::util::{is_strictly_within, is_within};
use brulion_vault::{ChangeSource, TRASH_FOLDER, Vault};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::protocol::{
    CleanupItemDto, CleanupItemKind, CleanupScanResult, CleanupTrashParams, CleanupTrashResult,
    DiffLineDto, DiffLineKind, HistoryEntryDto, HistoryListResult, HistoryReadResult,
    HistorySnapshotParams, NoteMode, PageQrResult, PageStatsDto, PeriodicKind, PeriodicListParams,
    PeriodicListResult, PeriodicNoteSummary, PeriodicOpenParams, PeriodicOpenResult, QrPartDto,
    RpcError, StatsSummaryParams, StatsSummaryResult, TemplateCreatePageParams,
    TemplateCreatePageResult, TemplateEntryDto, TemplateSaveFromPageParams,
    TemplateSaveFromPageResult, TemplatesListResult, TrashDeleteResult, TrashEmptyResult,
    TrashItemDto, TrashListResult, TrashRestoreResult, UiLanguage, VaultStatsDto,
};
use crate::security::note_display_title;
use crate::vault_ops::resolve_create_folder;

/// Time and locale context passed from [`crate::AppShell`] into lifecycle handlers.
#[derive(Debug, Clone)]
pub struct LifecycleContext {
    pub now_local: DateTime,
    pub tz: TimeZone,
    pub language: UiLanguage,
}

/// Device-local state directory inside the vault's ignored `.brulion/state` subfolder,
/// backing [`brulion_vault::History`] and [`brulion_vault::LocalStore`] across `StdFs` and `MemFs`.
pub fn vault_device_state_dir(clean_root: &str) -> String {
    let trimmed = clean_root.trim_end_matches('/');
    if trimmed.is_empty() {
        "/.brulion/state".to_string()
    } else {
        format!("{trimmed}/.brulion/state")
    }
}

// ---- Trash & Restore ----------------------------------------------------------------------------

pub fn build_trash_list(vault: &Vault, tz: &TimeZone) -> TrashListResult {
    let mut raw: Vec<(i64, TrashItemDto)> = vault
        .trash()
        .into_iter()
        .map(|stat| {
            let info = vault.trash_info(&stat.path);
            let original_path = if info.original.is_empty() {
                stat.path
                    .strip_prefix(&format!("{TRASH_FOLDER}/"))
                    .unwrap_or(&stat.path)
                    .to_string()
            } else {
                info.original
            };
            let title = if paths::is_markdown(&original_path) {
                paths::page_title(&original_path).to_string()
            } else {
                paths::basename(&original_path).to_string()
            };
            let deleted_ms = info.deleted_at_ms.unwrap_or(stat.mtime);
            let deleted_at = format_local_datetime(deleted_ms, tz);
            let size_bytes = u64::try_from(stat.size).unwrap_or(0);
            (
                deleted_ms,
                TrashItemDto {
                    trash_path: stat.path,
                    original_path,
                    title,
                    deleted_at,
                    size_bytes,
                },
            )
        })
        .collect();

    raw.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.trash_path.cmp(&b.1.trash_path))
    });

    TrashListResult {
        items: raw.into_iter().map(|(_, item)| item).collect(),
    }
}

pub fn restore_from_trash(
    vault: &mut Vault,
    raw_trash_path: &str,
) -> Result<TrashRestoreResult, RpcError> {
    let norm = paths::normalize(raw_trash_path.trim());
    if norm.is_empty() || !is_strictly_within(&norm, TRASH_FOLDER) {
        return Err(RpcError::invalid_params(format!(
            "Trash path must be inside {TRASH_FOLDER}/: {raw_trash_path}"
        )));
    }
    let restored_path = vault.restore(&norm, ChangeSource::User);
    if restored_path.is_empty() {
        let err = vault.error_string().to_string();
        if err.contains("does not exist") {
            return Err(RpcError::not_found(err));
        }
        return Err(RpcError::io(if err.is_empty() {
            format!("Could not restore trashed item: {norm}")
        } else {
            err
        }));
    }
    let page_id = paths::is_markdown(&restored_path).then(|| restored_path.clone());
    Ok(TrashRestoreResult {
        restored_path,
        page_id,
    })
}

pub fn delete_trash_permanently(
    vault: &mut Vault,
    raw_trash_path: &str,
) -> Result<TrashDeleteResult, RpcError> {
    let norm = paths::normalize(raw_trash_path.trim());
    if norm.is_empty() || !is_strictly_within(&norm, TRASH_FOLDER) {
        return Err(RpcError::invalid_params(format!(
            "Permanent delete is only allowed inside {TRASH_FOLDER}/: {raw_trash_path}"
        )));
    }
    let exists_in_trash = vault.trash().iter().any(|item| item.path == norm);
    if !exists_in_trash {
        return Err(RpcError::not_found(format!(
            "Trashed item not found: {norm}"
        )));
    }
    let ok = vault.remove_permanently(&norm, ChangeSource::User);
    if !ok {
        return Err(RpcError::io(vault.error_string().to_string()));
    }
    Ok(TrashDeleteResult { ok: true })
}

pub fn empty_vault_trash(vault: &mut Vault) -> Result<TrashEmptyResult, RpcError> {
    let removed_count = vault.trash().len();
    if !vault.empty_trash() {
        return Err(RpcError::io(vault.error_string().to_string()));
    }
    Ok(TrashEmptyResult { removed_count })
}

// ---- Page Version History -----------------------------------------------------------------------

pub fn build_history_list(
    vault: &mut Vault,
    raw_page_id: &str,
) -> Result<HistoryListResult, RpcError> {
    let norm = normalize_vault_path(raw_page_id, "pageId")?;
    let entries: Vec<HistoryEntryDto> = vault
        .history()
        .map(|history| {
            history
                .list(&norm)
                .into_iter()
                .map(|entry| HistoryEntryDto {
                    id: entry.id,
                    timestamp_ms: entry.time_ms,
                    size_bytes: u64::try_from(entry.size).unwrap_or(0),
                    reason: entry.reason,
                })
                .collect()
        })
        .unwrap_or_default();

    if !vault.exists(&norm) && entries.is_empty() {
        return Err(RpcError::not_found(format!("Page not found: {norm}")));
    }

    Ok(HistoryListResult {
        page_id: norm.clone(),
        path: norm,
        entries,
    })
}

pub fn read_history_snapshot(
    vault: &mut Vault,
    params: &HistorySnapshotParams,
) -> Result<HistoryReadResult, RpcError> {
    let norm = normalize_vault_path(&params.page_id, "pageId")?;
    let snapshot_id = params.snapshot_id.trim();
    if snapshot_id.is_empty() {
        return Err(RpcError::invalid_params("snapshotId cannot be empty"));
    }

    let content = load_verified_snapshot(vault, &norm, snapshot_id)?;
    let current_content = vault.read_text(&norm).unwrap_or_default();
    let diff_lines = compute_line_diff(&content, &current_content);

    Ok(HistoryReadResult {
        snapshot_id: snapshot_id.to_string(),
        content,
        current_content,
        diff_lines,
    })
}

pub fn load_verified_snapshot(
    vault: &Vault,
    norm_path: &str,
    snapshot_id: &str,
) -> Result<String, RpcError> {
    let history = vault
        .history()
        .ok_or_else(|| RpcError::not_found("Version history is not enabled for this vault"))?;
    let belongs_to_page = history
        .list(norm_path)
        .iter()
        .any(|entry| entry.id == snapshot_id);
    if !belongs_to_page {
        return Err(RpcError::not_found(format!(
            "Snapshot '{snapshot_id}' not found for page '{norm_path}'"
        )));
    }
    history.read(snapshot_id).ok_or_else(|| {
        RpcError::not_found(format!(
            "Snapshot content '{snapshot_id}' is missing for page '{norm_path}'"
        ))
    })
}

/// Prefix/suffix-trimmed LCS line diff between `old` (snapshot) and `new` (current content).
/// Falls back to a clean block replacement when the middle matrix exceeds 250,000 cells so very
/// large files never exhaust WASM memory.
pub fn compute_line_diff(old: &str, new: &str) -> Vec<DiffLineDto> {
    let old_lines = split_diff_lines(old);
    let new_lines = split_diff_lines(new);

    let mut prefix = 0;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }

    let mut suffix = 0;
    while old_lines.len() - suffix > prefix
        && new_lines.len() - suffix > prefix
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mut out = Vec::with_capacity(old_lines.len().max(new_lines.len()));
    for (idx, line) in old_lines.iter().take(prefix).enumerate() {
        out.push(DiffLineDto {
            kind: DiffLineKind::Context,
            text: (*line).to_string(),
            old_line: Some(idx + 1),
            new_line: Some(idx + 1),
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

        let mut i = 0;
        let mut j = 0;
        while i < m && j < n {
            if old_mid[i] == new_mid[j] {
                out.push(DiffLineDto {
                    kind: DiffLineKind::Context,
                    text: old_mid[i].to_string(),
                    old_line: Some(prefix + i + 1),
                    new_line: Some(prefix + j + 1),
                });
                i += 1;
                j += 1;
            } else if dp[(i + 1) * stride + j] >= dp[i * stride + (j + 1)] {
                out.push(DiffLineDto {
                    kind: DiffLineKind::Removed,
                    text: old_mid[i].to_string(),
                    old_line: Some(prefix + i + 1),
                    new_line: None,
                });
                i += 1;
            } else {
                out.push(DiffLineDto {
                    kind: DiffLineKind::Added,
                    text: new_mid[j].to_string(),
                    old_line: None,
                    new_line: Some(prefix + j + 1),
                });
                j += 1;
            }
        }
        while i < m {
            out.push(DiffLineDto {
                kind: DiffLineKind::Removed,
                text: old_mid[i].to_string(),
                old_line: Some(prefix + i + 1),
                new_line: None,
            });
            i += 1;
        }
        while j < n {
            out.push(DiffLineDto {
                kind: DiffLineKind::Added,
                text: new_mid[j].to_string(),
                old_line: None,
                new_line: Some(prefix + j + 1),
            });
            j += 1;
        }
    } else {
        for (i, line) in old_mid.iter().enumerate() {
            out.push(DiffLineDto {
                kind: DiffLineKind::Removed,
                text: (*line).to_string(),
                old_line: Some(prefix + i + 1),
                new_line: None,
            });
        }
        for (j, line) in new_mid.iter().enumerate() {
            out.push(DiffLineDto {
                kind: DiffLineKind::Added,
                text: (*line).to_string(),
                old_line: None,
                new_line: Some(prefix + j + 1),
            });
        }
    }

    for (k, line) in old_lines[old_end..].iter().enumerate() {
        out.push(DiffLineDto {
            kind: DiffLineKind::Context,
            text: (*line).to_string(),
            old_line: Some(old_end + k + 1),
            new_line: Some(new_end + k + 1),
        });
    }

    out
}

fn split_diff_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

// ---- Vault Cleanup ------------------------------------------------------------------------------

pub fn scan_vault_cleanup(vault: &mut Vault, index: &VaultIndex) -> CleanupScanResult {
    let config = vault.config().clone();
    let settings_note = paths::normalize(vault.settings_note());
    let unreferenced = unreferenced_files(index, &config);

    let mut items = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in unreferenced {
        if is_encrypted_note_path(&entry.path) {
            continue;
        }
        if entry.attachment {
            let size_bytes = vault
                .stat(&entry.path)
                .map_or(0, |s| u64::try_from(s.size).unwrap_or(0));
            total_bytes = total_bytes.saturating_add(size_bytes);
            items.push(CleanupItemDto {
                title: paths::basename(&entry.path).to_string(),
                path: entry.path,
                kind: CleanupItemKind::Attachment,
                size_bytes,
            });
        } else {
            // `unreferenced_files` already verifies 0 incoming references and excludes journals,
            // periodic notes, hidden files, and configured templates. Also enforce:
            // - not the settings note
            // - not inside `templates/` under any letter case
            // - 0 outgoing links to other pages
            if (!settings_note.is_empty() && entry.path == settings_note)
                || is_in_templates_folder(&entry.path, &config)
            {
                continue;
            }
            let has_outgoing_links = index
                .outgoing_links(&entry.path)
                .iter()
                .any(|link| link.target.as_deref() != Some(entry.path.as_str()));
            if has_outgoing_links {
                continue;
            }
            let size_bytes = vault
                .stat(&entry.path)
                .map_or(0, |s| u64::try_from(s.size).unwrap_or(0));
            total_bytes = total_bytes.saturating_add(size_bytes);
            items.push(CleanupItemDto {
                title: paths::page_title(&entry.path).to_string(),
                path: entry.path,
                kind: CleanupItemKind::OrphanPage,
                size_bytes,
            });
        }
    }

    CleanupScanResult { items, total_bytes }
}

pub fn trash_cleanup_paths(vault: &mut Vault, params: &CleanupTrashParams) -> CleanupTrashResult {
    let mut seen = HashSet::new();
    let mut trashed_paths = Vec::new();

    for raw in &params.paths {
        let norm = paths::normalize(raw.trim());
        if norm.is_empty()
            || !seen.insert(norm.clone())
            || is_within(&norm, TRASH_FOLDER)
            || is_hidden_path(&norm)
            || !vault.exists(&norm)
        {
            continue;
        }
        if vault.remove(&norm, ChangeSource::User) {
            trashed_paths.push(norm);
        }
    }

    CleanupTrashResult {
        trashed_count: trashed_paths.len(),
        trashed_paths,
    }
}

// ---- Periodic Notes -----------------------------------------------------------------------------

pub fn build_periodic_list(
    vault: &mut Vault,
    params: &PeriodicListParams,
    ctx: &LifecycleContext,
) -> PeriodicListResult {
    let today = ctx.now_local.date();
    let locale = ctx.language.to_dates_locale();
    let settings = vault.config().periodic();

    let current_weekly = build_current_periodic_summary(vault, Period::Week, today, locale);
    let current_monthly = build_current_periodic_summary(vault, Period::Month, today, locale);

    let mut weekly_raw: Vec<(Date, PeriodicNoteSummary)> = Vec::new();
    let mut monthly_raw: Vec<(Date, PeriodicNoteSummary)> = Vec::new();

    for file in vault.markdown_files() {
        if let Some(start) = date_from_path(Period::Week, &file.path, &settings) {
            weekly_raw.push((
                start,
                PeriodicNoteSummary {
                    period: PeriodicKind::Weekly,
                    date: iso_date(start),
                    label: period_label(Period::Week, start, locale),
                    path: file.path.clone(),
                    exists: true,
                    page_id: Some(file.path),
                },
            ));
        } else if let Some(start) = date_from_path(Period::Month, &file.path, &settings) {
            monthly_raw.push((
                start,
                PeriodicNoteSummary {
                    period: PeriodicKind::Monthly,
                    date: iso_date(start),
                    label: period_label(Period::Month, start, locale),
                    path: file.path.clone(),
                    exists: true,
                    page_id: Some(file.path),
                },
            ));
        }
    }

    weekly_raw.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
    monthly_raw.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));

    let weekly = match params.period {
        Some(PeriodicKind::Monthly) => Vec::new(),
        _ => weekly_raw.into_iter().map(|(_, s)| s).collect(),
    };
    let monthly = match params.period {
        Some(PeriodicKind::Weekly) => Vec::new(),
        _ => monthly_raw.into_iter().map(|(_, s)| s).collect(),
    };

    PeriodicListResult {
        current_weekly,
        current_monthly,
        weekly,
        monthly,
    }
}

pub fn open_periodic_note(
    vault: &mut Vault,
    params: &PeriodicOpenParams,
    ctx: &LifecycleContext,
) -> Result<PeriodicOpenResult, RpcError> {
    let core_period = to_core_period(params.period);
    let locale = ctx.language.to_dates_locale();
    let now = Now::new(ctx.now_local, ctx.tz.clone());
    let settings = vault.config().periodic();

    let target_date = match params
        .date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => parse_iso_date(raw)
            .or_else(|| {
                parse_period_phrase(
                    core_period,
                    raw,
                    &now,
                    Weekday::Monday,
                    locale,
                    Some(&settings),
                )
            })
            .ok_or_else(|| RpcError::invalid_params(format!("Invalid periodic date: {raw}")))?,
        None => ctx.now_local.date(),
    };

    let ensured = ensure_periodic_note(
        vault,
        core_period,
        target_date,
        &now,
        locale,
        ChangeSource::User,
    );
    if ensured.path.is_empty() || !ensured.error.is_empty() {
        return Err(RpcError::io(if ensured.error.is_empty() {
            "Could not open or create periodic note".to_string()
        } else {
            ensured.error
        }));
    }

    let label = period_label(core_period, target_date, locale);
    Ok(PeriodicOpenResult {
        page_id: ensured.path.clone(),
        path: ensured.path,
        label,
        period: params.period,
        created: ensured.created,
    })
}

fn build_current_periodic_summary(
    vault: &mut Vault,
    period: Period,
    today: Date,
    locale: UiLocale,
) -> PeriodicNoteSummary {
    let start = period_start(period, today).unwrap_or(today);
    let path = periodic_file_for(vault, period, today);
    let exists = !path.is_empty() && vault.exists(&path);
    PeriodicNoteSummary {
        period: from_core_period(period),
        date: iso_date(start),
        label: period_label(period, start, locale),
        page_id: exists.then(|| path.clone()),
        path,
        exists,
    }
}

fn to_core_period(kind: PeriodicKind) -> Period {
    match kind {
        PeriodicKind::Weekly => Period::Week,
        PeriodicKind::Monthly => Period::Month,
    }
}

fn from_core_period(period: Period) -> PeriodicKind {
    match period {
        Period::Week => PeriodicKind::Weekly,
        Period::Month => PeriodicKind::Monthly,
    }
}

// ---- Page Templates -----------------------------------------------------------------------------

pub fn build_templates_list(vault: &mut Vault) -> TemplatesListResult {
    let config = vault.config().clone();
    let files = vault.markdown_files();
    let mut templates = Vec::new();

    for file in files {
        if !is_in_templates_folder(&file.path, &config) {
            continue;
        }
        let content = vault.read_text(&file.path).unwrap_or_default();
        templates.push(TemplateEntryDto {
            name: paths::page_title(&file.path).to_string(),
            preview: template_preview(&content),
            path: file.path,
        });
    }

    templates.sort_by(|a, b| {
        to_lower(&a.name)
            .cmp(&to_lower(&b.name))
            .then_with(|| a.path.cmp(&b.path))
    });

    TemplatesListResult { templates }
}

pub fn create_page_from_template(
    vault: &mut Vault,
    params: &TemplateCreatePageParams,
    default_mode: NoteMode,
    ctx: &LifecycleContext,
) -> Result<TemplateCreatePageResult, RpcError> {
    let norm_template = normalize_vault_path(&params.template_path, "templatePath")?;
    let template_content = vault
        .read_text(&norm_template)
        .ok_or_else(|| RpcError::not_found(format!("Template not found: {norm_template}")))?;

    let title = params.title.trim();
    if title.is_empty() {
        return Err(RpcError::invalid_params("Page title cannot be empty"));
    }

    let expanded = apply_template(
        &template_content,
        &TemplateVars {
            now: ctx.now_local,
            title,
            locale: ctx.language.to_dates_locale(),
            end: None,
            variable: None,
        },
    )
    .text;

    let folder = resolve_create_folder(params.folder.as_deref(), vault.config());
    let created = create_page(
        vault,
        title,
        folder.as_deref(),
        Some(default_mode.into()),
        &expanded,
        ChangeSource::User,
    );
    if created.path.is_empty() {
        let detail = if created.problem.detail.is_empty() {
            created.problem.name
        } else {
            created.problem.detail
        };
        return Err(RpcError::invalid_params(format!(
            "Cannot create page '{title}': {detail}"
        )));
    }

    Ok(TemplateCreatePageResult {
        page_id: created.path.clone(),
        path: created.path,
    })
}

pub fn save_template_from_page(
    vault: &mut Vault,
    params: &TemplateSaveFromPageParams,
) -> Result<TemplateSaveFromPageResult, RpcError> {
    let norm_page = normalize_vault_path(&params.page_id, "pageId")?;
    let content = vault
        .read_text(&norm_page)
        .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm_page}")))?;

    let raw_name = params.template_name.trim();
    if raw_name.is_empty() {
        return Err(RpcError::invalid_params("Template name cannot be empty"));
    }
    let stem = strip_md_suffix(raw_name).trim();
    if stem.is_empty() {
        return Err(RpcError::invalid_params("Template name cannot be empty"));
    }
    let sanitized = paths::sanitize_file_name(stem);
    let configured = paths::normalize(&vault.config().templates_folder);
    let base_folder = if configured.is_empty() {
        "templates"
    } else {
        configured.as_str()
    };
    let folder = vault.existing_case(base_folder);
    let template_path = paths::join(&folder, &format!("{sanitized}.md"));
    if !vault.write_text(&template_path, &content, ChangeSource::User) {
        return Err(RpcError::io(vault.error_string().to_string()));
    }

    Ok(TemplateSaveFromPageResult {
        template_path,
        name: sanitized,
    })
}

fn is_in_templates_folder(path: &str, config: &VaultConfig) -> bool {
    let configured = paths::normalize(&config.templates_folder);
    (!configured.is_empty() && is_under_folder_ci(path, &configured))
        || is_under_folder_ci(path, "templates")
}

fn is_under_folder_ci(path: &str, folder: &str) -> bool {
    let folder_segs: Vec<&str> = folder.split('/').filter(|s| !s.is_empty()).collect();
    if folder_segs.is_empty() {
        return false;
    }
    let path_segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if path_segs.len() <= folder_segs.len() {
        return false;
    }
    folder_segs
        .iter()
        .zip(path_segs.iter())
        .all(|(a, b)| to_lower(a) == to_lower(b))
}

fn strip_md_suffix(name: &str) -> &str {
    let bytes = name.as_bytes();
    if bytes.len() >= 3 && bytes[bytes.len() - 3..].eq_ignore_ascii_case(b".md") {
        &name[..name.len() - 3]
    } else {
        name
    }
}

fn template_preview(content: &str) -> String {
    let body_start = find_frontmatter(content).map_or(0, |fm| fm.body_start);
    let body = &content[body_start..];
    let mut compact = String::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !compact.is_empty() {
            compact.push(' ');
        }
        compact.push_str(trimmed);
        if compact.chars().count() >= 140 {
            break;
        }
    }
    let truncated: String = compact.chars().take(140).collect();
    if compact.chars().count() > 140 {
        format!("{}…", truncated.trim_end())
    } else {
        truncated
    }
}

// ---- Page & Vault Statistics (`brulion-stats`) --------------------------------------------------

pub fn build_stats_summary(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &StatsSummaryParams,
    today: Date,
    override_page_content: Option<&str>,
) -> Result<StatsSummaryResult, RpcError> {
    let count_options = CountOptions { page: true };

    let page = match params
        .page_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            let norm = normalize_vault_path(raw, "pageId")?;
            let content = if let Some(decrypted) = override_page_content {
                decrypted.to_string()
            } else if is_encrypted_note_path(&norm) {
                if !vault.exists(&norm) {
                    return Err(RpcError::not_found(format!("Page not found: {norm}")));
                }
                String::new()
            } else {
                vault
                    .read_text(&norm)
                    .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
            };
            let stats = count_markdown(&content, &count_options);
            let lines = if content.is_empty() {
                0
            } else {
                content.split('\n').count()
            };
            let page_tasks = index.tasks_of(&norm);
            let open_tasks = page_tasks
                .iter()
                .filter(|t| is_open_task(t.task.status))
                .count();
            let done_tasks = page_tasks
                .iter()
                .filter(|t| t.task.status == TaskStatus::Done)
                .count();
            let outgoing_links = index.outgoing_links(&norm).len();
            let backlinks = index.backlinks(&norm).len();

            Some(PageStatsDto {
                page_id: norm.clone(),
                title: note_display_title(&norm),
                words: stats.words,
                characters: stats.characters,
                characters_no_spaces: stats.characters_no_spaces,
                reading_minutes: stats.reading_minutes,
                lines,
                open_tasks,
                done_tasks,
                outgoing_links,
                backlinks,
            })
        }
        None => None,
    };

    let markdown_files = vault.markdown_files();
    let total_pages = markdown_files.len();
    let mut total_words: usize = 0;
    let mut total_chars: usize = 0;
    let mut total_chars_no_spaces: usize = 0;

    for file in &markdown_files {
        let stats = if let Some(cached) = index.content(&file.path) {
            count_markdown(&cached, &count_options)
        } else if let Some(text) = vault.read_text(&file.path) {
            count_markdown(&text, &count_options)
        } else {
            continue;
        };
        total_words = total_words.saturating_add(stats.words);
        total_chars = total_chars.saturating_add(stats.characters);
        total_chars_no_spaces = total_chars_no_spaces.saturating_add(stats.characters_no_spaces);
    }

    let total_reading_minutes = reading_minutes(total_words);
    let all_tasks = index.tasks();
    let total_tasks_open = all_tasks
        .iter()
        .filter(|t| is_open_task(t.task.status))
        .count();
    let total_tasks_done = all_tasks
        .iter()
        .filter(|t| t.task.status == TaskStatus::Done)
        .count();
    let total_tags = index.tags().len();
    let total_attachments = index.attachments().len();

    let journal_dates: BTreeSet<Date> = index.journals().iter().map(|j| j.date).collect();
    let total_journal_days = journal_dates.len();
    let (current_journal_streak_days, longest_journal_streak_days) =
        compute_journal_streaks(&journal_dates, today);

    Ok(StatsSummaryResult {
        page,
        vault: VaultStatsDto {
            total_pages,
            total_journal_days,
            total_words,
            total_chars,
            total_chars_no_spaces,
            total_reading_minutes,
            total_tasks_open,
            total_tasks_done,
            total_tags,
            total_attachments,
            current_journal_streak_days,
            longest_journal_streak_days,
        },
    })
}

fn is_open_task(status: TaskStatus) -> bool {
    status != TaskStatus::Done && status != TaskStatus::Cancelled
}

fn compute_journal_streaks(dates: &BTreeSet<Date>, today: Date) -> (usize, usize) {
    if dates.is_empty() {
        return (0, 0);
    }

    let mut longest = 0usize;
    let mut run = 0usize;
    let mut prev: Option<Date> = None;
    for &date in dates {
        if prev.is_some_and(|p| days_to(p, date) == 1) {
            run += 1;
        } else {
            run = 1;
        }
        longest = longest.max(run);
        prev = Some(date);
    }

    let anchor = if dates.contains(&today) {
        Some(today)
    } else {
        add_days(today, -1).filter(|yesterday| dates.contains(yesterday))
    };

    let mut current = 0usize;
    let mut cursor = anchor;
    while let Some(day) = cursor {
        if !dates.contains(&day) {
            break;
        }
        current += 1;
        cursor = add_days(day, -1);
    }

    (current, longest)
}

// ---- Multi-part QR Code Note Sharing (`brulion-qr`) ---------------------------------------------

pub fn build_page_qr(vault: &mut Vault, raw_page_id: &str) -> Result<PageQrResult, RpcError> {
    let norm = normalize_vault_path(raw_page_id, "pageId")?;
    let content = vault
        .read_text(&norm)
        .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
    build_page_qr_for_content(&norm, &note_display_title(&norm), &content)
}

pub fn build_page_qr_for_content(
    page_id: &str,
    title: &str,
    content: &str,
) -> Result<PageQrResult, RpcError> {
    let title = title.to_string();
    let mut payload = note_text(
        content,
        &NoteTextOptions {
            format: TextFormat::Markdown,
            title: title.clone(),
            block_text: None,
        },
    );
    if payload.is_empty() {
        payload = content.trim().to_string();
    }
    if payload.is_empty() {
        payload = title.clone();
    }

    let mut chunks = split_text(&payload, MAX_BYTES);
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    let truncated = chunks.len() > MAX_CODES;
    chunks.truncate(MAX_CODES);

    let total = chunks.len();
    let mut parts = Vec::with_capacity(total);
    for (idx, chunk) in chunks.iter().enumerate() {
        let code =
            encode_qr(chunk).ok_or_else(|| RpcError::internal("Failed to encode QR code chunk"))?;
        let size = usize::try_from(code.size).unwrap_or(0);
        let mut rows = Vec::with_capacity(size);
        for y in 0..code.size {
            let mut row = String::with_capacity(size);
            for x in 0..code.size {
                row.push(if code.dark(x, y) { '1' } else { '0' });
            }
            rows.push(row);
        }
        parts.push(QrPartDto {
            index: idx + 1,
            total,
            size,
            rows,
        });
    }

    Ok(PageQrResult {
        page_id: page_id.to_string(),
        title,
        truncated,
        parts,
    })
}

// ---- Shared Helpers -----------------------------------------------------------------------------

fn normalize_vault_path(raw: &str, field_name: &str) -> Result<String, RpcError> {
    let norm = paths::normalize(raw.trim());
    if norm.is_empty() {
        return Err(RpcError::invalid_params(format!(
            "{field_name} cannot be empty"
        )));
    }
    Ok(norm)
}

fn is_hidden_path(path: &str) -> bool {
    path.starts_with('.') || path.contains("/.")
}

fn format_local_datetime(ms: i64, tz: &TimeZone) -> String {
    let Some(dt) = brulion_vault::fs::local_time(ms, tz) else {
        return String::new();
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute()
    )
}
