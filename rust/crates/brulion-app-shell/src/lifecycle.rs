//! Vault lifecycle (Trash & Restore, Page Version History diff/rollback, Vault Cleanup),
//! Periodic Notes (Weekly/Monthly) & Page Templates, Polish-aware Page & Vault Statistics
//! (`brulion-stats`), and Multi-part QR Code Note Sharing (`brulion-qr`).
//!
//! All file access operates exclusively through [`brulion_vault::Vault`] (over `VaultFs`) and all
//! time queries use the injected [`LifecycleContext`], ensuring 100% deterministic parity across
//! desktop, Android, and WebAssembly (`wasm32`) targets.

use std::collections::{BTreeSet, HashMap, HashSet};

use brulion_dates::{Date, Now, UiLocale, Weekday, add_days, days_to, iso_date, parse_iso_date};
use brulion_extensions::pageextension::{is_extension_page, is_page_extension};
use brulion_index::{VaultIndex, content_key, is_indexable};
use brulion_markdown::templates::{TemplateVars, apply_template};
use brulion_markdown::{TaskStatus, find_frontmatter, is_encrypted_note_path};
use brulion_notebook::cleanup::is_in_templates_folder;
use brulion_notebook::periodicnotes::{period_of_encrypted, periodic_file_for};
use brulion_notebook::{
    CleanupHost, CleanupScan, OpenSecrets, UnreadReason, create_page, encrypted_page_at,
    scan_cleanup, trash_unreferenced,
};
use brulion_periodic::{Period, date_from_path, parse_period_phrase, period_label, period_start};
use brulion_stats::{CountOptions, TextStats, count_markdown, reading_minutes};
use brulion_util::paths;
use brulion_util::unicode::to_lower;
use brulion_vault::util::is_strictly_within;
use brulion_vault::{ChangeSource, ChangeType, TRASH_FOLDER, Vault, VaultEvent};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::protocol::{
    CleanupItemDto, CleanupItemKind, CleanupScanResult, CleanupTrashParams, CleanupTrashResult,
    CleanupUnreadDto, CleanupUnreadReason, DiffLineDto, DiffLineKind, HistoryEntryDto,
    HistoryListResult, HistoryReadResult, HistorySnapshotParams, NoteMode, PageStatsDto,
    PeriodicKind, PeriodicListParams, PeriodicListResult, PeriodicNoteSummary, PeriodicOpenParams,
    PeriodicOpenResult, RpcError, StatsSummaryParams, StatsSummaryResult, TemplateCreatePageParams,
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

/// The device state folder inside the notebook, its ignored `.brulion/state`: where a host
/// without a data folder of its own keeps [`brulion_vault::History`] and
/// [`brulion_vault::LocalStore`] (the browser build over `MemFs`, tests), and where the app kept
/// them up to version 0.48 (`crate::device_state`).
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

/// What the clean-up offers. The notebook was compared with the disk just now.
pub fn scan_vault_cleanup(
    vault: &mut Vault,
    index: &VaultIndex,
    favorites: &HashSet<String>,
    secrets: &mut dyn OpenSecrets,
) -> CleanupScan {
    scan_cleanup(
        vault,
        index,
        &mut CleanupHost {
            favorites,
            is_extension: &|note| is_extension_page(note) || is_page_extension(note),
            secrets,
        },
    )
}

/// `cleanup.scan`'s answer.
pub fn cleanup_scan_result(scan: CleanupScan) -> CleanupScanResult {
    let uncertain = scan.is_uncertain();
    let items: Vec<CleanupItemDto> = scan
        .items
        .into_iter()
        .map(|item| {
            let path = item.file.path;
            let (title, kind) = if item.file.attachment {
                (paths::basename(&path), CleanupItemKind::Attachment)
            } else {
                (paths::page_title(&path), CleanupItemKind::OrphanPage)
            };
            CleanupItemDto {
                title: title.to_string(),
                kind,
                size_bytes: item.size_bytes,
                path,
            }
        })
        .collect();
    CleanupScanResult {
        total_bytes: items
            .iter()
            .fold(0, |sum, item| sum.saturating_add(item.size_bytes)),
        items,
        unread: scan
            .unread
            .into_iter()
            .map(|file| CleanupUnreadDto {
                path: file.path,
                names_unknown: file.names_unknown,
                reason: match file.reason {
                    UnreadReason::Damaged => CleanupUnreadReason::Damaged,
                    UnreadReason::CutShort => CleanupUnreadReason::CutShort,
                    UnreadReason::TooLarge => CleanupUnreadReason::TooLarge,
                    UnreadReason::NotUtf8 => CleanupUnreadReason::NotUtf8,
                    UnreadReason::Unreadable => CleanupUnreadReason::Unreadable,
                },
            })
            .collect(),
        locked_notes: scan.locked_notes,
        withheld: scan.withheld.len(),
        uncertain,
    }
}

/// Moves what was asked for to the trash, as far as `offered`, a scan of this moment, still
/// offers it.
pub fn trash_cleanup_paths(
    vault: &mut Vault,
    params: &CleanupTrashParams,
    offered: &CleanupScan,
) -> CleanupTrashResult {
    let moved = trash_unreferenced(vault, &params.paths, offered, params.even_if_uncertain);
    CleanupTrashResult {
        needs_confirmation: moved.needs_confirmation,
        trashed_count: moved.trashed.len(),
        trashed_paths: moved.trashed,
        kept_paths: moved.kept,
        failed_paths: moved.failed,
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
    let mut plain_weeks: HashSet<Date> = HashSet::new();
    let mut plain_months: HashSet<Date> = HashSet::new();

    for file in vault.markdown_files() {
        if !crate::unwritten::on_disk(vault, &file.path) {
            continue;
        }
        if let Some(start) = date_from_path(Period::Week, &file.path, &settings) {
            plain_weeks.insert(start);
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
            plain_months.insert(start);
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

    for file in vault.files_where(|f| !f.is_dir && is_encrypted_note_path(&f.path)) {
        if !crate::unwritten::on_disk(vault, &file.path) {
            continue;
        }
        if let Some(start) = period_of_encrypted(Period::Week, &file.path, &settings) {
            if !plain_weeks.contains(&start) {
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
            }
        } else if let Some(start) = period_of_encrypted(Period::Month, &file.path, &settings)
            && !plain_months.contains(&start)
        {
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

/// `periodic.open`: where the note of a week or a month is, or will be. Never writes: a period
/// without a note opens as what it starts with — its template, or nothing — and its first
/// change makes the file (`crate::unwritten`), as with a journal day.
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

    let path = periodic_file_for(vault, core_period, target_date);
    if path.is_empty() {
        return Err(RpcError::invalid_params(format!(
            "No {} note holds {}",
            match core_period {
                Period::Week => "weekly",
                Period::Month => "monthly",
            },
            iso_date(target_date)
        )));
    }

    let label = period_label(core_period, target_date, locale);
    Ok(PeriodicOpenResult {
        page_id: path.clone(),
        path,
        label,
        period: params.period,
        created: false,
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
    let exists =
        !path.is_empty() && (vault.exists(&path) || crate::unwritten::on_disk(vault, &path));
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

#[allow(dead_code)]
pub fn create_page_from_template(
    vault: &mut Vault,
    params: &TemplateCreatePageParams,
    default_mode: NoteMode,
    ctx: &LifecycleContext,
) -> Result<TemplateCreatePageResult, RpcError> {
    create_page_from_template_with_vars(vault, params, default_mode, ctx, None)
}

pub fn create_page_from_template_with_vars(
    vault: &mut Vault,
    params: &TemplateCreatePageParams,
    default_mode: NoteMode,
    ctx: &LifecycleContext,
    variable: Option<brulion_markdown::templates::TemplateVariable<'_>>,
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
            variable,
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
    if created.existing && is_encrypted_note_path(&created.path) {
        return Err(RpcError::invalid_params(format!(
            "Cannot create page '{title}': encrypted page already exists ({})",
            created.path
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
    if let Some(enc) = encrypted_page_at(vault, &template_path) {
        return Err(RpcError::invalid_params(format!(
            "Cannot save template '{sanitized}': encrypted page already exists ({enc})"
        )));
    }
    if !vault.write_text(&template_path, &content, ChangeSource::User) {
        return Err(RpcError::io(vault.error_string().to_string()));
    }

    Ok(TemplateSaveFromPageResult {
        template_path,
        name: sanitized,
    })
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

/// Cached word/character counts for a single Markdown file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileTextCounts {
    pub words: usize,
    pub characters: usize,
    pub characters_no_spaces: usize,
}

impl From<TextStats> for FileTextCounts {
    fn from(stats: TextStats) -> Self {
        Self {
            words: stats.words,
            characters: stats.characters,
            characters_no_spaces: stats.characters_no_spaces,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CachedFileStats {
    /// Content hash (`brulion_index::content_key`) of the Markdown text counted, or `None` when
    /// the file existed in `vault.markdown_files()` but could not be read.
    content_key: Option<u64>,
    counts: FileTextCounts,
    /// `true` when this entry tracks an indexed note in [`VaultIndex`]; `false` for unindexed
    /// Markdown files such as sync conflict copies.
    indexed: bool,
}

/// Incremental per-file Markdown statistics cache for an open vault.
///
/// Populated lazily on the first `stats.summary` request (so opening a vault incurs zero extra
/// `count_markdown` work on cold start), then updated incrementally via
/// [`VaultIndex::changes_since`] and [`VaultEvent`]s so editing one note recounts only that note
/// instead of every Markdown file in the vault. Across a same-vault reload (e.g. external edits),
/// the previous cache is carried forward and reconciled by `(path, content_key)` so unchanged
/// files are not recounted either.
#[derive(Debug, Clone)]
pub struct VaultStatsCache {
    initialized: bool,
    needs_reconcile: bool,
    options: CountOptions,
    files: HashMap<String, CachedFileStats>,
    total_words: u64,
    total_chars: u64,
    total_chars_no_spaces: u64,
    index_serial: u64,
    index_version: Option<i64>,
    dirty_unindexed: HashSet<String>,
}

impl Default for VaultStatsCache {
    fn default() -> Self {
        Self {
            initialized: false,
            needs_reconcile: false,
            options: CountOptions { page: true },
            files: HashMap::new(),
            total_words: 0,
            total_chars: 0,
            total_chars_no_spaces: 0,
            index_serial: 0,
            index_version: None,
            dirty_unindexed: HashSet::new(),
        }
    }
}

impl VaultStatsCache {
    /// Carries previously cached `(path, content_key) -> counts` entries across a same-vault
    /// reload (external file changes) so unchanged notes do not need to be recounted on the next
    /// `stats.summary` call.
    pub fn carry_across_reload(mut self) -> Self {
        if !self.initialized {
            return Self::default();
        }
        self.needs_reconcile = true;
        self.dirty_unindexed.clear();
        self
    }

    /// Forces the next [`Self::sync_with`] call to reconcile against `vault.markdown_files()`,
    /// still reusing cached entries whose `(path, content_key)` and [`CountOptions`] match.
    pub fn mark_reconcile(&mut self) {
        if self.initialized {
            self.needs_reconcile = true;
        }
    }

    /// Records [`VaultEvent`]s observed during `sync_vault_events` so non-indexed Markdown files
    /// (such as sync conflict copies) stay accurately synchronized alongside [`VaultIndex`].
    pub fn note_vault_events(&mut self, events: &[VaultEvent]) {
        if !self.initialized {
            return;
        }
        for event in events {
            match event {
                VaultEvent::Changed { changes, .. } => {
                    for c in changes {
                        match c.kind {
                            ChangeType::Created | ChangeType::Modified => {
                                if paths::is_markdown(&c.path) && !is_indexable(&c.path) {
                                    self.dirty_unindexed.insert(c.path.clone());
                                }
                            }
                            ChangeType::Deleted => {
                                if paths::is_markdown(&c.path)
                                    && (!is_indexable(&c.path)
                                        || self.files.get(&c.path).is_some_and(|e| !e.indexed))
                                {
                                    self.dirty_unindexed.insert(c.path.clone());
                                }
                            }
                            ChangeType::Renamed => {
                                if paths::is_markdown(&c.old_path)
                                    && (!is_indexable(&c.old_path)
                                        || self.files.get(&c.old_path).is_some_and(|e| !e.indexed))
                                {
                                    self.dirty_unindexed.insert(c.old_path.clone());
                                }
                                if paths::is_markdown(&c.path) && !is_indexable(&c.path) {
                                    self.dirty_unindexed.insert(c.path.clone());
                                }
                            }
                        }
                    }
                }
                VaultEvent::ConfigChanged => {
                    // Vault config changes may reclassify ignored/journal/dialect behavior;
                    // reconcile cheaply by content_key on the next stats request.
                    self.needs_reconcile = true;
                }
                _ => {}
            }
        }
    }

    /// Brings the cache up to date with `vault` and `index` under `options`, invoking `count_fn`
    /// only for Markdown files whose content or `options` changed.
    pub fn sync_with<F>(
        &mut self,
        vault: &mut Vault,
        index: &VaultIndex,
        options: CountOptions,
        mut count_fn: F,
    ) where
        F: FnMut(&str, &CountOptions) -> TextStats,
    {
        if !self.initialized
            || self.needs_reconcile
            || self.options != options
            || self.index_serial != index.serial()
            || self.index_version.is_none()
        {
            self.reconcile(vault, index, options, &mut count_fn);
            return;
        }

        let prev_ver = self.index_version.expect("checked is_some above");
        if prev_ver != index.version() {
            let changes = index.changes_since(prev_ver);
            if !changes.complete {
                self.reconcile(vault, index, options, &mut count_fn);
                return;
            }
            for path in &changes.notes {
                if !paths::is_markdown(path) {
                    continue;
                }
                if let Some(idx_entry) = index.shared_entry(path) {
                    let ck = Some(idx_entry.content_key);
                    if self
                        .files
                        .get(path.as_ref())
                        .is_some_and(|prev| prev.content_key == ck && prev.indexed)
                    {
                        continue;
                    }
                    let counts = FileTextCounts::from(count_fn(&idx_entry.content, &options));
                    self.upsert_entry(
                        path.to_string(),
                        CachedFileStats {
                            content_key: ck,
                            counts,
                            indexed: true,
                        },
                    );
                } else if vault.exists(path) && !paths::is_ignored(path) {
                    self.dirty_unindexed.insert(path.to_string());
                } else {
                    self.remove_entry(path);
                }
            }
            self.index_version = Some(index.version());
        }

        if !self.dirty_unindexed.is_empty() {
            let dirty: Vec<String> = self.dirty_unindexed.drain().collect();
            for path in dirty {
                if !paths::is_markdown(&path) || paths::is_ignored(&path) || !vault.exists(&path) {
                    self.remove_entry(&path);
                    continue;
                }
                if let Some(idx_entry) = index.shared_entry(&path) {
                    let ck = Some(idx_entry.content_key);
                    if self
                        .files
                        .get(&path)
                        .is_some_and(|prev| prev.content_key == ck && prev.indexed)
                    {
                        continue;
                    }
                    let counts = FileTextCounts::from(count_fn(&idx_entry.content, &options));
                    self.upsert_entry(
                        path,
                        CachedFileStats {
                            content_key: ck,
                            counts,
                            indexed: true,
                        },
                    );
                } else if let Some(text) = vault.read_text_shared(&path) {
                    let ck = Some(content_key(&text));
                    if self
                        .files
                        .get(&path)
                        .is_some_and(|prev| prev.content_key == ck && !prev.indexed)
                    {
                        continue;
                    }
                    let counts = FileTextCounts::from(count_fn(&text, &options));
                    self.upsert_entry(
                        path,
                        CachedFileStats {
                            content_key: ck,
                            counts,
                            indexed: false,
                        },
                    );
                } else {
                    self.upsert_entry(
                        path,
                        CachedFileStats {
                            content_key: None,
                            counts: FileTextCounts::default(),
                            indexed: false,
                        },
                    );
                }
            }
        }
    }

    fn reconcile<F>(
        &mut self,
        vault: &mut Vault,
        index: &VaultIndex,
        options: CountOptions,
        count_fn: &mut F,
    ) where
        F: FnMut(&str, &CountOptions) -> TextStats,
    {
        let reuse_prev = self.initialized && self.options == options;
        let mut prev_files = if reuse_prev {
            std::mem::take(&mut self.files)
        } else {
            self.files.clear();
            HashMap::new()
        };
        self.dirty_unindexed.clear();

        let markdown_files = vault.markdown_files();
        let mut next_files = HashMap::with_capacity(markdown_files.len());
        let mut total_words: u64 = 0;
        let mut total_chars: u64 = 0;
        let mut total_chars_no_spaces: u64 = 0;

        for file in markdown_files {
            let entry = if let Some(idx_entry) = index.shared_entry(&file.path) {
                let ck = Some(idx_entry.content_key);
                if let Some(prev) = prev_files.remove(&file.path)
                    && prev.content_key == ck
                {
                    CachedFileStats {
                        content_key: ck,
                        counts: prev.counts,
                        indexed: true,
                    }
                } else {
                    let counts = FileTextCounts::from(count_fn(&idx_entry.content, &options));
                    CachedFileStats {
                        content_key: ck,
                        counts,
                        indexed: true,
                    }
                }
            } else if let Some(text) = vault.read_text_shared(&file.path) {
                let ck = Some(content_key(&text));
                if let Some(prev) = prev_files.remove(&file.path)
                    && prev.content_key == ck
                {
                    CachedFileStats {
                        content_key: ck,
                        counts: prev.counts,
                        indexed: false,
                    }
                } else {
                    let counts = FileTextCounts::from(count_fn(&text, &options));
                    CachedFileStats {
                        content_key: ck,
                        counts,
                        indexed: false,
                    }
                }
            } else {
                CachedFileStats {
                    content_key: None,
                    counts: FileTextCounts::default(),
                    indexed: false,
                }
            };

            total_words = total_words.saturating_add(entry.counts.words as u64);
            total_chars = total_chars.saturating_add(entry.counts.characters as u64);
            total_chars_no_spaces =
                total_chars_no_spaces.saturating_add(entry.counts.characters_no_spaces as u64);
            next_files.insert(file.path, entry);
        }

        self.files = next_files;
        self.total_words = total_words;
        self.total_chars = total_chars;
        self.total_chars_no_spaces = total_chars_no_spaces;
        self.options = options;
        self.index_serial = index.serial();
        self.index_version = Some(index.version());
        self.initialized = true;
        self.needs_reconcile = false;
    }

    fn remove_entry(&mut self, path: &str) {
        if let Some(old) = self.files.remove(path) {
            self.total_words = self.total_words.saturating_sub(old.counts.words as u64);
            self.total_chars = self
                .total_chars
                .saturating_sub(old.counts.characters as u64);
            self.total_chars_no_spaces = self
                .total_chars_no_spaces
                .saturating_sub(old.counts.characters_no_spaces as u64);
        }
    }

    fn upsert_entry(&mut self, path: String, next: CachedFileStats) {
        if let Some(old) = self.files.insert(path, next) {
            self.total_words = self.total_words.saturating_sub(old.counts.words as u64);
            self.total_chars = self
                .total_chars
                .saturating_sub(old.counts.characters as u64);
            self.total_chars_no_spaces = self
                .total_chars_no_spaces
                .saturating_sub(old.counts.characters_no_spaces as u64);
        }
        self.total_words = self.total_words.saturating_add(next.counts.words as u64);
        self.total_chars = self
            .total_chars
            .saturating_add(next.counts.characters as u64);
        self.total_chars_no_spaces = self
            .total_chars_no_spaces
            .saturating_add(next.counts.characters_no_spaces as u64);
    }

    fn cached_counts_for(
        &self,
        path: &str,
        index: &VaultIndex,
        content: &str,
    ) -> Option<FileTextCounts> {
        let entry = self.files.get(path)?;
        if entry.indexed
            && let Some(idx_entry) = index.shared_entry(path)
            && &*idx_entry.content == content
            && entry.content_key == Some(idx_entry.content_key)
        {
            return Some(entry.counts);
        }
        if entry.content_key == Some(content_key(content)) {
            return Some(entry.counts);
        }
        None
    }

    pub fn total_pages(&self) -> usize {
        self.files.len()
    }

    pub fn totals(&self) -> FileTextCounts {
        FileTextCounts {
            words: usize::try_from(self.total_words).unwrap_or(usize::MAX),
            characters: usize::try_from(self.total_chars).unwrap_or(usize::MAX),
            characters_no_spaces: usize::try_from(self.total_chars_no_spaces).unwrap_or(usize::MAX),
        }
    }
}

pub fn build_stats_summary(
    vault: &mut Vault,
    index: &VaultIndex,
    stats_cache: &mut VaultStatsCache,
    params: &StatsSummaryParams,
    today: Date,
    override_page_content: Option<&str>,
    markdown_count_calls: &mut u64,
) -> Result<StatsSummaryResult, RpcError> {
    build_stats_summary_with_counter(
        vault,
        index,
        stats_cache,
        params,
        today,
        override_page_content,
        |text, options| {
            *markdown_count_calls = markdown_count_calls.saturating_add(1);
            count_markdown(text, options)
        },
    )
}

pub fn build_stats_summary_with_counter<F>(
    vault: &mut Vault,
    index: &VaultIndex,
    stats_cache: &mut VaultStatsCache,
    params: &StatsSummaryParams,
    today: Date,
    override_page_content: Option<&str>,
    mut count_fn: F,
) -> Result<StatsSummaryResult, RpcError>
where
    F: FnMut(&str, &CountOptions) -> TextStats,
{
    let count_options = CountOptions { page: true };

    // Validate pageId before touching the vault stats cache so invalid/missing pages return the
    // exact same errors as before.
    let requested_page = match params
        .page_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            let norm = normalize_vault_path(raw, "pageId")?;
            let page_source = if let Some(decrypted) = override_page_content {
                PageStatsSource::Override(decrypted)
            } else if is_encrypted_note_path(&norm) {
                if !vault.exists(&norm) {
                    return Err(RpcError::not_found(format!("Page not found: {norm}")));
                }
                PageStatsSource::LockedEncrypted
            } else {
                let text = vault
                    .read_text_shared(&norm)
                    .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
                PageStatsSource::VaultText(text)
            };
            Some((norm, page_source))
        }
        None => None,
    };

    // Bring incremental vault totals up to date first (recounting only changed files), so an open
    // Markdown page can reuse its cached counts with zero redundant `count_markdown` call.
    stats_cache.sync_with(vault, index, count_options, &mut count_fn);

    let page = requested_page.map(|(norm, source)| {
        let (counts, lines) = match source {
            PageStatsSource::Override(text) => {
                let stats = FileTextCounts::from(count_fn(text, &count_options));
                let lines = count_lines(text);
                (stats, lines)
            }
            PageStatsSource::LockedEncrypted => (FileTextCounts::default(), 0),
            PageStatsSource::VaultText(text) => {
                let counts = stats_cache
                    .cached_counts_for(&norm, index, &text)
                    .unwrap_or_else(|| FileTextCounts::from(count_fn(&text, &count_options)));
                let lines = count_lines(&text);
                (counts, lines)
            }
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

        PageStatsDto {
            page_id: norm.clone(),
            title: note_display_title(&norm),
            words: counts.words,
            characters: counts.characters,
            characters_no_spaces: counts.characters_no_spaces,
            reading_minutes: reading_minutes(counts.words),
            lines,
            open_tasks,
            done_tasks,
            outgoing_links,
            backlinks,
        }
    });

    let total_pages = stats_cache.total_pages();
    let totals = stats_cache.totals();
    let total_words = totals.words;
    let total_chars = totals.characters;
    let total_chars_no_spaces = totals.characters_no_spaces;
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
    // Standalone Bases are database views, not attachments (as in `attachments.list`).
    let total_attachments = index
        .attachments()
        .iter()
        .filter(|p| !paths::is_base_path(p))
        .count();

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

enum PageStatsSource<'a> {
    Override(&'a str),
    LockedEncrypted,
    VaultText(std::sync::Arc<str>),
}

fn count_lines(content: &str) -> usize {
    if content.is_empty() {
        0
    } else {
        content.split('\n').count()
    }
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use brulion_notebook::dialect_config;
    use brulion_vault::{MemFs, VaultClock};

    use super::*;
    use crate::vault_ops::sync_vault_events_with_stats;

    struct TestVaultClock;

    impl VaultClock for TestVaultClock {
        fn now_ms(&self) -> i64 {
            1_796_652_000_000
        }

        fn time_zone(&self) -> TimeZone {
            TimeZone::UTC
        }
    }

    fn open_test_vault(fs: &MemFs) -> (Vault, VaultIndex) {
        let clock: Arc<dyn VaultClock> = Arc::new(TestVaultClock);
        let mut vault = Vault::new(
            "/vault",
            "/vault/.brulion/state",
            Arc::new(fs.clone()),
            clock,
        );
        vault.open().expect("open vault");
        let mut index = VaultIndex::new(dialect_config(vault.config()));
        for file in vault.markdown_files() {
            if let Some(text) = vault.read_text(&file.path) {
                index.update(&file.path, &text);
            }
        }
        (vault, index)
    }

    fn reference_full_totals(
        vault: &mut Vault,
        index: &VaultIndex,
        options: &CountOptions,
    ) -> (usize, FileTextCounts) {
        let files = vault.markdown_files();
        let mut totals = FileTextCounts::default();
        for f in &files {
            let stats = if let Some(cached) = index.content(&f.path) {
                count_markdown(&cached, options)
            } else if let Some(text) = vault.read_text(&f.path) {
                count_markdown(&text, options)
            } else {
                continue;
            };
            totals.words = totals.words.saturating_add(stats.words);
            totals.characters = totals.characters.saturating_add(stats.characters);
            totals.characters_no_spaces = totals
                .characters_no_spaces
                .saturating_add(stats.characters_no_spaces);
        }
        (files.len(), totals)
    }

    #[test]
    fn vault_stats_cache_recounts_only_changed_file_and_invalidates_on_count_options_change() {
        let fs = MemFs::new();
        fs.mkdir_p("/vault");
        fs.write_file(
            "/vault/Front.md",
            b"---\ntitle: Zaz\xc3\xb3\xc5\x82\xc4\x87\ntags: [test]\n---\n# Nag\xc5\x82\xc3\xb3wek\nS\xc5\x82owa polskie \xc4\x85\xc4\x87\xc4\x99\xc5\x82\xc5\x84\xc3\xb3\xc5\x9b\xc5\xba\xc5\xbc.\n",
            None,
        );
        for i in 1..=8 {
            fs.write_file(
                &format!("/vault/Note{i}.md"),
                format!("# Notatka {i}\nTreść numer {i}: żółw i gęś.\n").as_bytes(),
                None,
            );
        }

        let (mut vault, mut index) = open_test_vault(&fs);
        let mut cache = VaultStatsCache::default();

        // 1. Cold sync counts every markdown file once (9 files).
        let mut calls = 0usize;
        cache.sync_with(&mut vault, &index, CountOptions { page: true }, |t, o| {
            calls += 1;
            count_markdown(t, o)
        });
        assert_eq!(calls, 9);
        assert_eq!(
            (cache.total_pages(), cache.totals()),
            reference_full_totals(&mut vault, &index, &CountOptions { page: true })
        );

        // 2. Edit one note -> hook fires exactly ONCE.
        assert!(vault.write_text(
            "Note3.md",
            "# Notatka 3\nZmieniona treść z 1\u{00A0}500 słowami: ąćęłńóśźż.\n",
            ChangeSource::User
        ));
        sync_vault_events_with_stats(&mut vault, &mut index, &mut cache);
        calls = 0;
        cache.sync_with(&mut vault, &index, CountOptions { page: true }, |t, o| {
            calls += 1;
            count_markdown(t, o)
        });
        assert_eq!(calls, 1, "editing 1 note must recount only that 1 note");
        assert_eq!(
            (cache.total_pages(), cache.totals()),
            reference_full_totals(&mut vault, &index, &CountOptions { page: true })
        );

        // 3. Changing CountOptions (`page: true` -> `page: false`) forces a full recount so
        //    frontmatter lines in Front.md are counted accurately.
        calls = 0;
        cache.sync_with(&mut vault, &index, CountOptions { page: false }, |t, o| {
            calls += 1;
            count_markdown(t, o)
        });
        assert_eq!(
            calls, 9,
            "CountOptions change must recount all cached files"
        );
        let (ref_pages, ref_totals) =
            reference_full_totals(&mut vault, &index, &CountOptions { page: false });
        assert_eq!(
            (cache.total_pages(), cache.totals()),
            (ref_pages, ref_totals)
        );
        assert!(
            ref_totals.words
                > reference_full_totals(&mut vault, &index, &CountOptions { page: true })
                    .1
                    .words
        );

        // 4. Non-indexed conflict copy created & removed via sync_vault_events_with_stats stays exact.
        let conflict = "Note1.sync-conflict-20261207-140000-ABCDEFG.md";
        assert!(vault.write_text(conflict, "Konfliktowa treść: źdźbło.\n", ChangeSource::User));
        sync_vault_events_with_stats(&mut vault, &mut index, &mut cache);
        calls = 0;
        cache.sync_with(&mut vault, &index, CountOptions { page: false }, |t, o| {
            calls += 1;
            count_markdown(t, o)
        });
        assert_eq!(calls, 1);
        assert_eq!(
            (cache.total_pages(), cache.totals()),
            reference_full_totals(&mut vault, &index, &CountOptions { page: false })
        );

        assert!(vault.remove_permanently(conflict, ChangeSource::User));
        sync_vault_events_with_stats(&mut vault, &mut index, &mut cache);
        calls = 0;
        cache.sync_with(&mut vault, &index, CountOptions { page: false }, |t, o| {
            calls += 1;
            count_markdown(t, o)
        });
        assert_eq!(calls, 0, "deleting a conflict copy needs zero recounts");
        assert_eq!(
            (cache.total_pages(), cache.totals()),
            reference_full_totals(&mut vault, &index, &CountOptions { page: false })
        );
    }
}
