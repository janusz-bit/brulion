//! Workspace tools & services for Phase 9 Milestones 3 & 4:
//! - JSON Canvas (`canvas.read`, `canvas.save`) backed by `brulion-canvas` + `VaultFs`
//! - Sync conflicts (`conflicts.list`, `conflicts.resolve`) over real conflict sibling files
//! - Global search & replace (`replace.preview`, `replace.apply`) backed by `fancy-regex` + `Vault`
//! - Attachments gallery (`attachments.list`) backed by `VaultIndex::attachments` & `backlinks`
//! - Vault encryption detection & app lock helpers (`lock.*`)
//! - Live notification center (`notifications.list`, `notifications.markAllRead`)

use std::collections::{BTreeSet, HashMap, HashSet};

use brulion_canvas::{
    Canvas, Edge, FILE_TYPE, GROUP_TYPE, LINK_TYPE, Node, TEXT_TYPE, canvas_title, is_canvas_path,
    read_canvas, write_canvas,
};
use brulion_comments::{Comment, parse_comment, serialize_comment};
use brulion_dates::{clock_time, format_date_short};
use brulion_index::VaultIndex;
use brulion_markdown::{find_encrypted_fragments, is_encrypted_note_path, may_contain_encrypted};
use brulion_notebook::is_replaceable_note;
use brulion_qtjson::{JsonString, Value as QtJsonValue};
use brulion_reminders::{local, upcoming_notifications};
use brulion_sync::conflicts::parse_brulion_conflict;
use brulion_sync::diff::{DIFF_BUDGET, diff_comm};
use brulion_sync::merge::{MergeHunk, merge3};
use brulion_text::{BACKTRACK_LIMIT, fnv1a64_hex, fold_key, split_lines};
use brulion_util::{paths, unicode};
use brulion_vault::config::{COMMENTS_FOLDER, is_comment_path};
use brulion_vault::{ChangeSource, FileStat, Vault, VaultFs};
use fancy_regex::{Captures, Regex, RegexBuilder};
use jiff::tz::TimeZone;

use crate::conflict_host::{self, ConflictCopy};
use crate::editor::PageEditorSession;
use crate::planning::PlanningContext;
use crate::protocol::{
    AgentThread, AgentThreadState, AttachmentFilterKind, AttachmentItem, AttachmentKind,
    AttachmentReference, AttachmentsListParams, AttachmentsListResult, CanvasDocument, CanvasEdge,
    CanvasListResult, CanvasNode, CanvasSaveParams, CanvasSummaryDto, ConflictEntry,
    ConflictHunkDto, ConflictHunkKind, ConflictResolutionChoice, ConflictsListResult,
    ConflictsResolveParams, ConflictsResolveResult, DestinationKind, NavigateTarget,
    NotificationItem, NotificationKind, NotificationsListResult, ReplaceApplyParams,
    ReplaceApplyResult, ReplaceFileMatch, ReplacePreviewParams, ReplacePreviewResult,
    ReplaceSample, RpcError, UiLanguage,
};
use crate::vault_ops::{ViewContext, format_updated_at, sync_vault_events};

const CANVAS_TITLE_PREFIX: &str = "shell/canvas/title/";
const OCR_SNIPPET_PREFIX: &str = "shell/ocr/";
const MAX_CONFLICT_PREVIEW_CHARS: usize = 4_000;
const MAX_REPLACE_SAMPLES_PER_FILE: usize = 5;
const MAX_PDF_SCAN_BYTES: u64 = 2 * 1024 * 1024;

// ---- JSON Canvas (`canvas.read`, `canvas.save`) -------------------------------------------------

/// List all JSON Canvas (`.canvas`) files in `vault` with title, node/edge counts, and mtime.
pub fn list_canvas_documents(vault: &mut Vault, ctx: &ViewContext) -> CanvasListResult {
    let mut files: Vec<FileStat> = vault
        .files()
        .into_iter()
        .filter(|f| is_canvas_path(&f.path))
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));

    let mut canvases = Vec::with_capacity(files.len());
    for stat in files {
        let title = load_canvas_title(vault, &stat.path);
        let (node_count, edge_count) = vault
            .read_text(&stat.path)
            .and_then(|raw| read_canvas(&raw).ok())
            .map_or((0, 0), |c| (c.nodes.len(), c.edges.len()));
        canvases.push(CanvasSummaryDto {
            id: stat.path.clone(),
            path: stat.path,
            title,
            node_count,
            edge_count,
            updated_at: format_updated_at(stat.mtime, ctx.today, &ctx.tz, ctx.language),
        });
    }
    CanvasListResult { canvases }
}

/// Read a `.canvas` file from `vault` via `brulion-canvas`, returning an empty document with the
/// requested `canvas_id` when no file exists yet.
pub fn read_canvas_document(
    vault: &mut Vault,
    canvas_id: &str,
) -> Result<CanvasDocument, RpcError> {
    let trimmed = canvas_id.trim();
    if trimmed.is_empty() {
        return Err(RpcError::invalid_params("canvasId cannot be empty"));
    }
    let vault_path = resolve_canvas_path(trimmed, vault)?;
    let title = load_canvas_title(vault, &vault_path);

    let Some(raw) = vault.read_text(&vault_path) else {
        return Ok(CanvasDocument {
            id: trimmed.to_string(),
            title,
            nodes: Vec::new(),
            edges: Vec::new(),
        });
    };

    let parsed = read_canvas(&raw)
        .map_err(|err| RpcError::io(format!("Invalid JSON Canvas '{vault_path}': {err:?}")))?;

    let nodes = parsed
        .nodes
        .into_iter()
        .map(|n| {
            let kind = (!n.r#type.is_empty()).then(|| n.r#type.clone());
            let page_id = if n.is_file() && !n.file.is_empty() {
                Some(n.file.clone())
            } else {
                None
            };
            let text = if n.is_text() {
                n.text
            } else if n.is_file() {
                if !n.text.is_empty() {
                    n.text
                } else {
                    paths::page_title(&n.file).to_string()
                }
            } else if n.is_group() {
                n.label.clone()
            } else if n.is_link() {
                n.url.clone()
            } else {
                n.text
            };
            CanvasNode {
                id: n.id,
                kind,
                x: n.x,
                y: n.y,
                width: n.width,
                height: n.height,
                text,
                color: (!n.color.is_empty()).then_some(n.color),
                page_id,
                subpath: (!n.subpath.is_empty()).then_some(n.subpath),
                url: (!n.url.is_empty()).then_some(n.url),
                label: (!n.label.is_empty()).then_some(n.label),
                background: (!n.background.is_empty()).then_some(n.background),
                background_style: (!n.background_style.is_empty()).then_some(n.background_style),
            }
        })
        .collect();

    let edges = parsed
        .edges
        .into_iter()
        .map(|e| CanvasEdge {
            id: e.id,
            from_node: e.from_node,
            to_node: e.to_node,
            label: (!e.label.is_empty()).then_some(e.label),
            from_side: (!e.from_side.is_empty()).then_some(e.from_side),
            to_side: (!e.to_side.is_empty()).then_some(e.to_side),
            from_end: (!e.from_end.is_empty()).then_some(e.from_end),
            to_end: (!e.to_end.is_empty()).then_some(e.to_end),
            color: (!e.color.is_empty()).then_some(e.color),
        })
        .collect();

    Ok(CanvasDocument {
        id: trimmed.to_string(),
        title,
        nodes,
        edges,
    })
}

/// Persist a [`CanvasDocument`] to a real JSON Canvas 1.0 `.canvas` file in `vault` using
/// `brulion_canvas::write_canvas`, preserving existing `Layout`, `Origin`, unknown fields, and
/// plugin `styleAttributes` losslessly when updating an existing file, then synchronize `VaultIndex`.
pub fn save_canvas_document(
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &CanvasSaveParams,
) -> Result<CanvasDocument, RpcError> {
    let trimmed_id = params.canvas.id.trim();
    if trimmed_id.is_empty() {
        return Err(RpcError::invalid_params("canvas.id cannot be empty"));
    }
    let vault_path = resolve_canvas_path(trimmed_id, vault)?;

    let existing = vault
        .read_text(&vault_path)
        .and_then(|raw| read_canvas(&raw).ok());
    let mut existing_nodes: HashMap<String, Node> = existing
        .as_ref()
        .map(|c| c.nodes.iter().map(|n| (n.id.clone(), n.clone())).collect())
        .unwrap_or_default();
    let mut existing_edges: HashMap<String, Edge> = existing
        .as_ref()
        .map(|c| c.edges.iter().map(|e| (e.id.clone(), e.clone())).collect())
        .unwrap_or_default();
    let existing_layout = existing.and_then(|c| c.layout);

    let nodes = params
        .canvas
        .nodes
        .iter()
        .map(|n| {
            let prev = existing_nodes.remove(&n.id);
            let page_id = n
                .page_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let url = n.url.as_deref().map(str::trim).filter(|s| !s.is_empty());
            let resolved_kind = match n.kind.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(k) => k,
                None => {
                    if page_id.is_some() {
                        FILE_TYPE
                    } else if url.is_some() {
                        LINK_TYPE
                    } else if let Some(p) = &prev {
                        p.r#type.as_str()
                    } else {
                        TEXT_TYPE
                    }
                }
            };
            let origin = prev.as_ref().and_then(|p| p.origin.clone());
            match resolved_kind {
                FILE_TYPE => Node {
                    id: n.id.clone(),
                    r#type: FILE_TYPE.to_string(),
                    x: n.x,
                    y: n.y,
                    width: n.width,
                    height: n.height,
                    color: n.color.clone().unwrap_or_default(),
                    file: page_id
                        .map(str::to_owned)
                        .or_else(|| prev.as_ref().map(|p| p.file.clone()))
                        .unwrap_or_default(),
                    subpath: n
                        .subpath
                        .clone()
                        .or_else(|| prev.as_ref().map(|p| p.subpath.clone()))
                        .unwrap_or_default(),
                    origin,
                    ..Node::default()
                },
                LINK_TYPE => Node {
                    id: n.id.clone(),
                    r#type: LINK_TYPE.to_string(),
                    x: n.x,
                    y: n.y,
                    width: n.width,
                    height: n.height,
                    color: n.color.clone().unwrap_or_default(),
                    url: url.map(str::to_owned).unwrap_or_else(|| n.text.clone()),
                    origin,
                    ..Node::default()
                },
                GROUP_TYPE => Node {
                    id: n.id.clone(),
                    r#type: GROUP_TYPE.to_string(),
                    x: n.x,
                    y: n.y,
                    width: n.width,
                    height: n.height,
                    color: n.color.clone().unwrap_or_default(),
                    label: n.label.clone().unwrap_or_else(|| n.text.clone()),
                    background: n
                        .background
                        .clone()
                        .or_else(|| prev.as_ref().map(|p| p.background.clone()))
                        .unwrap_or_default(),
                    background_style: n
                        .background_style
                        .clone()
                        .or_else(|| prev.as_ref().map(|p| p.background_style.clone()))
                        .unwrap_or_default(),
                    origin,
                    ..Node::default()
                },
                other => Node {
                    id: n.id.clone(),
                    r#type: other.to_string(),
                    x: n.x,
                    y: n.y,
                    width: n.width,
                    height: n.height,
                    color: n.color.clone().unwrap_or_default(),
                    text: n.text.clone(),
                    origin,
                    ..Node::default()
                },
            }
        })
        .collect();

    let edges = params
        .canvas
        .edges
        .iter()
        .map(|e| {
            let prev = existing_edges.remove(&e.id);
            Edge {
                id: e.id.clone(),
                from_node: e.from_node.clone(),
                from_side: e
                    .from_side
                    .clone()
                    .or_else(|| prev.as_ref().map(|p| p.from_side.clone()))
                    .unwrap_or_default(),
                from_end: e
                    .from_end
                    .clone()
                    .or_else(|| prev.as_ref().map(|p| p.from_end.clone()))
                    .unwrap_or_default(),
                to_node: e.to_node.clone(),
                to_side: e
                    .to_side
                    .clone()
                    .or_else(|| prev.as_ref().map(|p| p.to_side.clone()))
                    .unwrap_or_default(),
                to_end: e
                    .to_end
                    .clone()
                    .or_else(|| prev.as_ref().map(|p| p.to_end.clone()))
                    .unwrap_or_default(),
                color: e
                    .color
                    .clone()
                    .or_else(|| prev.as_ref().map(|p| p.color.clone()))
                    .unwrap_or_default(),
                label: e.label.clone().unwrap_or_default(),
                origin: prev.and_then(|p| p.origin),
            }
        })
        .collect();

    let raw = Canvas {
        nodes,
        edges,
        layout: existing_layout,
    };
    let serialized = write_canvas(&raw);
    if !vault.write_text(&vault_path, &serialized, ChangeSource::User) {
        return Err(RpcError::io(vault.error_string().to_string()));
    }

    let trimmed_title = params.canvas.title.trim();
    let effective_title = if trimmed_title.is_empty() {
        canvas_title(&vault_path)
    } else {
        save_canvas_title(vault, &vault_path, trimmed_title);
        trimmed_title.to_string()
    };

    sync_vault_events(vault, index);

    Ok(CanvasDocument {
        id: trimmed_id.to_string(),
        title: effective_title,
        nodes: params.canvas.nodes.clone(),
        edges: params.canvas.edges.clone(),
    })
}

fn resolve_canvas_path(canvas_id: &str, vault: &mut Vault) -> Result<String, RpcError> {
    let norm = paths::normalize(canvas_id);
    if norm.is_empty() {
        return Err(RpcError::invalid_params("canvasId cannot be empty"));
    }
    if is_canvas_path(&norm) {
        return Ok(norm);
    }
    let direct = format!("{norm}.canvas");
    if vault.exists(&direct) {
        return Ok(direct);
    }
    let nested = format!("canvases/{norm}.canvas");
    if vault.exists(&nested) {
        return Ok(nested);
    }
    Ok(direct)
}

fn load_canvas_title(vault: &Vault, vault_path: &str) -> String {
    let key = format!("{CANVAS_TITLE_PREFIX}{vault_path}");
    if let Some(stored) = vault
        .store_ref()
        .get(&key)
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return stored.to_string();
    }
    let derived = canvas_title(vault_path);
    if derived.is_empty() {
        vault_path.to_string()
    } else {
        derived
    }
}

fn save_canvas_title(vault: &mut Vault, vault_path: &str, title: &str) {
    let key = format!("{CANVAS_TITLE_PREFIX}{vault_path}");
    vault
        .store()
        .set(&key, QtJsonValue::String(JsonString::new(title)));
}

// ---- Sync Conflicts (`conflicts.list`, `conflicts.resolve`) -------------------------------------

const COMMENT_KNOWN_KEYS: [&str; 6] =
    ["note", "block", "author", "created", "reply-to", "resolved"];

#[derive(Debug, Clone)]
struct ConflictDescriptor {
    conflict_path: String,
    original_path: String,
    stamped_time: Option<String>,
}

impl ConflictDescriptor {
    fn as_copy(&self) -> ConflictCopy {
        ConflictCopy {
            original: self.original_path.clone(),
            copy: self.conflict_path.clone(),
            time: self.stamped_time.clone().unwrap_or_default(),
        }
    }
}

fn is_comment_file_path(path: &str) -> bool {
    path != COMMENTS_FOLDER && is_comment_path(path)
}

/// All files in `vault` that may hold sync conflict copies: tracked regular notebook files
/// (`Vault::files`), comment files under `.brulion/comments/` (`Vault::notebook_data_files`),
/// the conflict copies of the notebook's settings (`Vault::settings_conflict_files`:
/// `.brulion/config.conflict-*.json`, `.brulion/config.sync-conflict-*.json`), and the persisted
/// agents' threads (`Vault::chat_data_files`: `.brulion/chats/<name>.conflict-*.json` among them).
fn conflict_candidate_files(vault: &mut Vault) -> Vec<FileStat> {
    let mut files = vault.files();
    files.extend(
        vault
            .notebook_data_files()
            .into_iter()
            .filter(|f| !f.is_dir && is_comment_file_path(&f.path)),
    );
    files.extend(vault.settings_conflict_files());
    files.extend(vault.chat_data_files().into_iter().filter(|f| !f.is_dir));
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files
}

/// The original a conflict copy at `path` belongs to (`None`: no conflict copy).
pub(crate) fn conflict_original(path: &str) -> Option<String> {
    parse_conflict_copy(&paths::normalize(path.trim())).map(|desc| desc.original_path)
}

/// True when `path` is a Syncthing (`*.sync-conflict-*`), Brulion (`*.conflict-*`), or generic
/// (`*.conflict.*`) conflict copy.
pub fn is_any_conflict_copy(path: &str) -> bool {
    paths::is_conflict_copy(path) || parse_conflict_copy(path).is_some()
}

/// Count real conflict sibling files in `vault` (including the copies of `.brulion/comments/`,
/// `.brulion/config.json` and `.brulion/chats/`).
pub fn count_conflict_copies(vault: &mut Vault) -> usize {
    conflict_candidate_files(vault)
        .iter()
        .filter(|f| parse_conflict_copy(&f.path).is_some())
        .count()
}

/// List all detected sync conflict sibling files in `vault` (including the copies of
/// `.brulion/comments/`, `.brulion/config.json` and `.brulion/chats/`) with real local and remote
/// previews.
///
/// The base of a regular file's conflict is the `History` version `ConflictResolver` merges over
/// (`conflict_host::merge_base`); a comment's is its newest snapshot from before the copy.
pub fn list_conflicts(vault: &mut Vault, ctx: &ViewContext, now_ms: i64) -> ConflictsListResult {
    let files = conflict_candidate_files(vault);

    let mut conflicts = Vec::new();
    for stat in files {
        let Some(desc) = parse_conflict_copy(&stat.path) else {
            continue;
        };
        let local_text = vault.read_text(&desc.original_path).unwrap_or_default();
        let remote_text = vault.read_text(&desc.conflict_path).unwrap_or_default();
        let base_content = if is_comment_file_path(&desc.original_path) {
            find_conflict_base_snapshot(vault, &desc.original_path, stat.mtime)
        } else {
            conflict_host::merge_base(vault, &desc.as_copy(), now_ms, &ctx.tz)
        };
        let hunks = build_conflict_hunks(base_content.as_deref(), &local_text, &remote_text);
        let local_updated_at = vault
            .stat(&desc.original_path)
            .map_or_else(String::new, |s| {
                format_updated_at(s.mtime, ctx.today, &ctx.tz, ctx.language)
            });
        let remote_updated_at = if stat.mtime > 0 {
            format_updated_at(stat.mtime, ctx.today, &ctx.tz, ctx.language)
        } else {
            desc.stamped_time.unwrap_or_default()
        };

        conflicts.push(ConflictEntry {
            id: desc.conflict_path,
            path: desc.original_path,
            local_updated_at,
            remote_updated_at,
            local_preview: truncate_preview(&local_text),
            remote_preview: truncate_preview(&remote_text),
            base_preview: base_content.as_deref().map(truncate_preview),
            local_content: local_text,
            remote_content: remote_text,
            base_content,
            hunks,
        });
    }

    ConflictsListResult { conflicts }
}

/// Resolve one sync conflict file on `vault` (`local`, `remote`, `both`, or `merged`), move the
/// conflict sibling file to `.trash/`, sync `VaultIndex`, and refresh open editor sessions.
///
/// Regular files go through `brulion-app-io`'s `ConflictResolver` (`conflict_host`): drawings and
/// JSON Canvas boards are merged by element and node, text 3-way over a `History` base. Shared
/// comments (`.brulion/comments/`) keep their field-wise comment merge.
pub fn resolve_conflict(
    vault: &mut Vault,
    index: &mut VaultIndex,
    sessions: &mut HashMap<String, PageEditorSession>,
    params: &ConflictsResolveParams,
    now_ms: i64,
    tz: &TimeZone,
) -> Result<ConflictsResolveResult, RpcError> {
    let norm_id = paths::normalize(params.conflict_id.trim());
    let matched = conflict_candidate_files(vault)
        .into_iter()
        .find_map(|stat| {
            let desc = parse_conflict_copy(&stat.path)?;
            if desc.conflict_path == params.conflict_id || desc.conflict_path == norm_id {
                Some((desc, stat.mtime))
            } else {
                None
            }
        });

    let Some((desc, conflict_mtime)) = matched else {
        let remaining = count_conflict_copies(vault);
        sync_vault_events(vault, index);
        return Ok(ConflictsResolveResult {
            resolved: false,
            remaining,
        });
    };

    if is_comment_file_path(&desc.original_path) {
        resolve_comment_conflict(vault, &desc, conflict_mtime, params)?;
    } else {
        conflict_host::resolve(
            vault,
            &desc.as_copy(),
            params.choice,
            params.merged_content.as_deref(),
            now_ms,
            tz,
        )?;
    }
    // A drawing whose notes differ keeps its copy after its strokes were merged.
    let resolved = !vault.exists(&desc.conflict_path);

    let remaining = count_conflict_copies(vault);
    sync_vault_events(vault, index);
    index.flush_search();

    sessions.remove(&desc.conflict_path);
    if let Some(session) = sessions.get_mut(&desc.original_path)
        && let Some(updated) = vault.read_text(&desc.original_path)
    {
        session.sync_from_source(&updated);
    }

    Ok(ConflictsResolveResult {
        resolved,
        remaining,
    })
}

/// Resolve a conflict copy of a shared comment (`.brulion/comments/<id>.md`): "both" merges the
/// two comments field by field; the copy goes to `.trash/`.
fn resolve_comment_conflict(
    vault: &mut Vault,
    desc: &ConflictDescriptor,
    conflict_mtime: i64,
    params: &ConflictsResolveParams,
) -> Result<(), RpcError> {
    match params.choice {
        ConflictResolutionChoice::Local => {
            if !vault.remove(&desc.conflict_path, ChangeSource::User) {
                return Err(RpcError::io(vault.error_string().to_string()));
            }
        }
        ConflictResolutionChoice::Remote => {
            let Some(remote) = vault.read_text(&desc.conflict_path) else {
                return Err(RpcError::io(vault.error_string().to_string()));
            };
            if !vault.write_text(&desc.original_path, &remote, ChangeSource::User) {
                return Err(RpcError::io(vault.error_string().to_string()));
            }
            if !vault.remove(&desc.conflict_path, ChangeSource::User) {
                return Err(RpcError::io(vault.error_string().to_string()));
            }
        }
        ConflictResolutionChoice::Both => {
            let local_text = vault.read_text(&desc.original_path).unwrap_or_default();
            let Some(remote_text) = vault.read_text(&desc.conflict_path) else {
                return Err(RpcError::io(vault.error_string().to_string()));
            };
            let base = find_conflict_base_snapshot(vault, &desc.original_path, conflict_mtime);
            let merged = merge_comment_versions(
                &desc.original_path,
                base.as_deref(),
                &local_text,
                &remote_text,
            );
            if !vault.write_text(&desc.original_path, &merged, ChangeSource::User) {
                return Err(RpcError::io(vault.error_string().to_string()));
            }
            if !vault.remove(&desc.conflict_path, ChangeSource::User) {
                return Err(RpcError::io(vault.error_string().to_string()));
            }
        }
        ConflictResolutionChoice::Merged => {
            let Some(merged) = params.merged_content.as_deref() else {
                return Err(RpcError::invalid_params(
                    "mergedContent is required when choice is 'merged'",
                ));
            };
            if !vault.write_text(&desc.original_path, merged, ChangeSource::User) {
                return Err(RpcError::io(vault.error_string().to_string()));
            }
            if !vault.remove(&desc.conflict_path, ChangeSource::User) {
                return Err(RpcError::io(vault.error_string().to_string()));
            }
        }
    }

    Ok(())
}

fn find_conflict_base_snapshot(
    vault: &Vault,
    original_path: &str,
    conflict_mtime: i64,
) -> Option<String> {
    let history = vault.history()?;
    let entries = history.list(original_path);
    let candidate = entries
        .iter()
        .find(|entry| conflict_mtime <= 0 || entry.time_ms <= conflict_mtime)
        .or_else(|| entries.last())?;
    history.read(&candidate.id)
}

fn build_conflict_hunks(base: Option<&str>, local: &str, remote: &str) -> Vec<ConflictHunkDto> {
    if let Some(base_text) = base {
        let merged = merge3(base_text, local, remote);
        if merged
            .hunks
            .iter()
            .any(|h| matches!(h, MergeHunk::Conflict { .. }))
        {
            return merged
                .hunks
                .into_iter()
                .map(|hunk| match hunk {
                    MergeHunk::Ok(lines) => ConflictHunkDto {
                        kind: ConflictHunkKind::Ok,
                        lines,
                        base: Vec::new(),
                        local: Vec::new(),
                        remote: Vec::new(),
                    },
                    MergeHunk::Conflict {
                        base,
                        local,
                        remote,
                    } => ConflictHunkDto {
                        kind: ConflictHunkKind::Conflict,
                        lines: Vec::new(),
                        base,
                        local,
                        remote,
                    },
                })
                .collect();
        }
    }

    let local_lines: Vec<String> = local.lines().map(String::from).collect();
    let remote_lines: Vec<String> = remote.lines().map(String::from).collect();
    let parts = diff_comm(&local_lines, &remote_lines, DIFF_BUDGET);
    let mut hunks = Vec::with_capacity(parts.len());
    for part in parts {
        if part.common {
            if !part.common_lines.is_empty() {
                hunks.push(ConflictHunkDto {
                    kind: ConflictHunkKind::Ok,
                    lines: part.common_lines,
                    base: Vec::new(),
                    local: Vec::new(),
                    remote: Vec::new(),
                });
            }
        } else if !part.a.is_empty() || !part.b.is_empty() {
            hunks.push(ConflictHunkDto {
                kind: ConflictHunkKind::Conflict,
                lines: Vec::new(),
                base: Vec::new(),
                local: part.a,
                remote: part.b,
            });
        }
    }
    hunks
}

fn parse_conflict_copy(path: &str) -> Option<ConflictDescriptor> {
    if let Some(sc) = paths::parse_syncthing_conflict(path) {
        return Some(ConflictDescriptor {
            conflict_path: path.to_string(),
            original_path: sc.original,
            stamped_time: Some(sc.time),
        });
    }
    if let Some(bc) = parse_brulion_conflict(path) {
        return Some(ConflictDescriptor {
            conflict_path: path.to_string(),
            original_path: bc.original,
            stamped_time: Some(bc.time),
        });
    }

    let base = paths::basename(path);
    let lower = base.to_ascii_lowercase();
    let dir = paths::dirname(path);

    for marker in [".sync-conflict-", ".conflict-"] {
        if let Some(at) = lower.rfind(marker) {
            let head = &base[..at];
            let tail = &base[at + marker.len()..];
            if head.is_empty() {
                continue;
            }
            let ext = tail.rfind('.').map_or("", |dot| &tail[dot..]);
            return Some(ConflictDescriptor {
                conflict_path: path.to_string(),
                original_path: paths::join(dir, &format!("{head}{ext}")),
                stamped_time: None,
            });
        }
    }

    if let Some(at) = lower.rfind(".conflict.") {
        let head = &base[..at];
        let tail = &base[at + ".conflict.".len()..];
        if !head.is_empty() && !tail.is_empty() {
            let ext = match tail.rfind('.') {
                Some(dot) => tail[dot..].to_string(),
                None => format!(".{tail}"),
            };
            return Some(ConflictDescriptor {
                conflict_path: path.to_string(),
                original_path: paths::join(dir, &format!("{head}{ext}")),
                stamped_time: None,
            });
        }
    }

    None
}

pub(crate) fn merge_both_versions(local_text: &str, remote_text: &str) -> String {
    if local_text.is_empty() {
        return remote_text.to_string();
    }
    if remote_text.is_empty() {
        return local_text.to_string();
    }
    let sep = if local_text.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    format!("{local_text}{sep}---\n\n{remote_text}")
}

/// Merge two versions of a `.brulion/comments/<id>.md` file cleanly without duplicating or
/// corrupting YAML frontmatter or `reply-to` links, using a 3-way field/body merge whenever a
/// `History` base snapshot is available.
fn merge_comment_versions(
    original_path: &str,
    base: Option<&str>,
    local: &str,
    remote: &str,
) -> String {
    let comment_id = paths::strip_markdown_extension(paths::basename(original_path));
    let local_parsed = parse_comment(comment_id, local);
    let remote_parsed = parse_comment(comment_id, remote);

    match (local_parsed, remote_parsed) {
        (Some(local_c), Some(remote_c)) => {
            let effective_base =
                base.filter(|b| b.trim() != local.trim() && b.trim() != remote.trim());
            let base_parsed = effective_base.and_then(|b| parse_comment(comment_id, b));
            let base_ref = base_parsed.as_ref();

            let (created, created_offset) = if (local_c.created, local_c.created_offset)
                == (remote_c.created, remote_c.created_offset)
            {
                (local_c.created, local_c.created_offset)
            } else if let Some(b) = base_ref {
                if (local_c.created, local_c.created_offset) == (b.created, b.created_offset) {
                    (remote_c.created, remote_c.created_offset)
                } else {
                    (local_c.created, local_c.created_offset)
                }
            } else if local_c.created.is_some() {
                (local_c.created, local_c.created_offset)
            } else {
                (remote_c.created, remote_c.created_offset)
            };

            let resolved = if local_c.resolved == remote_c.resolved {
                local_c.resolved
            } else if let Some(b) = base_ref {
                if local_c.resolved == b.resolved {
                    remote_c.resolved
                } else {
                    local_c.resolved
                }
            } else {
                local_c.resolved || remote_c.resolved
            };

            let merged = Comment {
                id: comment_id.to_string(),
                note: merge_comment_field(
                    base_ref.map(|b| b.note.as_str()),
                    &local_c.note,
                    &remote_c.note,
                ),
                block: merge_comment_field(
                    base_ref.map(|b| b.block.as_str()),
                    &local_c.block,
                    &remote_c.block,
                ),
                author: merge_comment_field(
                    base_ref.map(|b| b.author.as_str()),
                    &local_c.author,
                    &remote_c.author,
                ),
                created,
                created_offset,
                reply_to: merge_comment_field(
                    base_ref.map(|b| b.reply_to.as_str()),
                    &local_c.reply_to,
                    &remote_c.reply_to,
                ),
                resolved,
                text: merge_comment_body(
                    base_ref.map(|b| b.text.as_str()),
                    &local_c.text,
                    &remote_c.text,
                ),
            };
            let extra_base = base_ref.and(effective_base);
            let extra_previous = merge_comment_extra_frontmatter(extra_base, local, remote);
            serialize_comment(&merged, &extra_previous)
        }
        (Some(mut local_c), None) => {
            let remote_trimmed = remote.trim();
            if !remote_trimmed.is_empty() && remote_trimmed != local_c.text.trim() {
                local_c.text = merge_both_versions(
                    local_c.text.trim_end_matches(['\r', '\n']),
                    remote.trim_end_matches(['\r', '\n']),
                );
            }
            serialize_comment(&local_c, local)
        }
        (None, Some(mut remote_c)) => {
            let local_trimmed = local.trim();
            if !local_trimmed.is_empty() && local_trimmed != remote_c.text.trim() {
                remote_c.text = merge_both_versions(
                    local.trim_end_matches(['\r', '\n']),
                    remote_c.text.trim_end_matches(['\r', '\n']),
                );
            }
            serialize_comment(&remote_c, remote)
        }
        (None, None) => merge_both_versions(local, remote),
    }
}

fn merge_comment_field(base: Option<&str>, local: &str, remote: &str) -> String {
    if local == remote {
        return local.to_string();
    }
    if let Some(b) = base {
        if local == b {
            return remote.to_string();
        }
        if remote == b {
            return local.to_string();
        }
    }
    if !local.is_empty() {
        local.to_string()
    } else {
        remote.to_string()
    }
}

fn merge_comment_body(base: Option<&str>, local: &str, remote: &str) -> String {
    let local_trimmed = local.trim();
    let remote_trimmed = remote.trim();
    if local_trimmed == remote_trimmed {
        return local.to_string();
    }
    if local_trimmed.is_empty() {
        return remote.to_string();
    }
    if remote_trimmed.is_empty() {
        return local.to_string();
    }
    if let Some(b) = base {
        let base_trimmed = b.trim();
        if local_trimmed == base_trimmed {
            return remote.to_string();
        }
        if remote_trimmed == base_trimmed {
            return local.to_string();
        }
        let merged = merge3(b, local, remote);
        if !merged
            .hunks
            .iter()
            .any(|h| matches!(h, MergeHunk::Conflict { .. }))
        {
            return merged.text;
        }
    }
    merge_both_versions(
        local.trim_end_matches(['\r', '\n']),
        remote.trim_end_matches(['\r', '\n']),
    )
}

fn extract_comment_extra_frontmatter(text: &str) -> Vec<(String, String)> {
    if !text.starts_with("---\n") && !text.starts_with("---\r\n") {
        return Vec::new();
    }
    let Some(first_nl) = text.find('\n') else {
        return Vec::new();
    };
    let start = first_nl + 1;
    let mut at = start;
    while at < text.len() {
        let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
        if text[at..end].trim() == "---" {
            let mut out = Vec::new();
            for raw in text[start..at].split('\n') {
                let line = raw.trim();
                if line.is_empty() {
                    continue;
                }
                let key = match line.find(':') {
                    Some(colon) if colon > 0 => unicode::to_lower(line[..colon].trim()),
                    _ => String::new(),
                };
                if !COMMENT_KNOWN_KEYS.contains(&key.as_str()) {
                    out.push((key, line.to_string()));
                }
            }
            return out;
        }
        at = end + 1;
    }
    Vec::new()
}

fn find_extra_key<'a>(entries: &'a [(String, String)], key: &str) -> Option<&'a str> {
    entries
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, line)| line.as_str())
}

fn merge_comment_extra_frontmatter(base: Option<&str>, local: &str, remote: &str) -> String {
    let base_extra = base
        .map(extract_comment_extra_frontmatter)
        .unwrap_or_default();
    let local_extra = extract_comment_extra_frontmatter(local);
    let remote_extra = extract_comment_extra_frontmatter(remote);

    let mut merged_lines: Vec<String> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();

    for (key, local_line) in &local_extra {
        if key.is_empty() {
            if !merged_lines.contains(local_line) {
                merged_lines.push(local_line.clone());
            }
            continue;
        }
        if !seen_keys.insert(key.clone()) {
            continue;
        }
        let base_line = find_extra_key(&base_extra, key);
        match find_extra_key(&remote_extra, key) {
            Some(remote_line) => {
                if local_line == remote_line {
                    merged_lines.push(local_line.clone());
                } else if base_line.is_some_and(|b| b == local_line) {
                    merged_lines.push(remote_line.to_string());
                } else {
                    merged_lines.push(local_line.clone());
                }
            }
            None => {
                if !base_line.is_some_and(|b| b == local_line) {
                    merged_lines.push(local_line.clone());
                }
            }
        }
    }

    for (key, remote_line) in &remote_extra {
        if key.is_empty() {
            if !merged_lines.contains(remote_line) {
                merged_lines.push(remote_line.clone());
            }
            continue;
        }
        if !seen_keys.insert(key.clone()) {
            continue;
        }
        let base_line = find_extra_key(&base_extra, key);
        if !base_line.is_some_and(|b| b == remote_line) {
            merged_lines.push(remote_line.clone());
        }
    }

    if merged_lines.is_empty() {
        String::new()
    } else {
        format!("---\n{}\n---\n", merged_lines.join("\n"))
    }
}

fn truncate_preview(text: &str) -> String {
    if text.chars().count() <= MAX_CONFLICT_PREVIEW_CHARS {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(MAX_CONFLICT_PREVIEW_CHARS).collect();
        out.push('…');
        out
    }
}

// ---- Global Search & Replace (`replace.preview`, `replace.apply`) -------------------------------

/// Scan all replaceable Markdown notes in `vault` and return a preview of every match without
/// modifying any file. Returns a structured `RpcError` on invalid regular expressions.
pub fn preview_replace(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &ReplacePreviewParams,
) -> Result<ReplacePreviewResult, RpcError> {
    let case_sensitive = params.case_sensitive.unwrap_or(false);
    let use_regex = params.regex.unwrap_or(false);
    let Some(re) = compile_replace_regex(&params.find, case_sensitive, use_regex)? else {
        return Ok(ReplacePreviewResult {
            total_matches: 0,
            files: Vec::new(),
        });
    };

    let mut md_files = vault.markdown_files();
    md_files.sort_by(|a, b| a.path.cmp(&b.path));

    let mut total_matches = 0usize;
    let mut files = Vec::new();

    for stat in md_files {
        let path = &stat.path;
        if !is_replaceable_note(path) || is_any_conflict_copy(path) {
            continue;
        }
        let Some(content) = vault.read_text(path) else {
            continue;
        };

        let lines = split_lines(&content);
        let mut file_matches = 0usize;
        let mut samples = Vec::new();

        for (idx, line) in lines.iter().enumerate() {
            if idx + 1 == lines.len() && line.text.is_empty() && line.eol.is_none() {
                continue;
            }
            let (count, after) = replace_in_line(line.text, &re, &params.replace, use_regex)?;
            if count > 0 {
                file_matches += count;
                if samples.len() < MAX_REPLACE_SAMPLES_PER_FILE {
                    samples.push(ReplaceSample {
                        line: idx + 1,
                        before: line.text.to_string(),
                        after,
                    });
                }
            }
        }

        if file_matches > 0 {
            total_matches += file_matches;
            let page_title = index
                .note(path)
                .map(|n| n.title.clone())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| paths::page_title(path).to_string());
            files.push(ReplaceFileMatch {
                page_id: path.clone(),
                page_title,
                count: file_matches,
                samples,
            });
        }
    }

    Ok(ReplacePreviewResult {
        total_matches,
        files,
    })
}

/// Apply search-and-replace across all replaceable Markdown pages (or only `params.page_ids`),
/// writing changes through `vault`, syncing `VaultIndex` + full-text search, and refreshing open
/// editor sessions.
pub fn apply_replace(
    vault: &mut Vault,
    index: &mut VaultIndex,
    sessions: &mut HashMap<String, PageEditorSession>,
    params: &ReplaceApplyParams,
) -> Result<ReplaceApplyResult, RpcError> {
    let case_sensitive = params.case_sensitive.unwrap_or(false);
    let use_regex = params.regex.unwrap_or(false);
    let Some(re) = compile_replace_regex(&params.find, case_sensitive, use_regex)? else {
        return Ok(ReplaceApplyResult {
            replaced_count: 0,
            modified_pages: 0,
        });
    };

    let allowed: Option<HashSet<String>> = params.page_ids.as_ref().map(|ids| {
        ids.iter()
            .map(|id| paths::normalize(id.trim()))
            .filter(|id| !id.is_empty())
            .collect()
    });

    let mut md_files = vault.markdown_files();
    md_files.sort_by(|a, b| a.path.cmp(&b.path));

    let mut replaced_count = 0usize;
    let mut modified_pages = 0usize;

    for stat in md_files {
        let path = &stat.path;
        if !is_replaceable_note(path) || is_any_conflict_copy(path) {
            continue;
        }
        if let Some(filter) = &allowed
            && !filter.contains(path)
        {
            continue;
        }
        let Some(content) = vault.read_text(path) else {
            continue;
        };

        let lines = split_lines(&content);
        let mut rebuilt = String::with_capacity(content.len());
        let mut file_hits = 0usize;

        for (idx, line) in lines.iter().enumerate() {
            if idx + 1 == lines.len() && line.text.is_empty() && line.eol.is_none() {
                continue;
            }
            let (count, after) = replace_in_line(line.text, &re, &params.replace, use_regex)?;
            file_hits += count;
            rebuilt.push_str(&after);
            rebuilt.push_str(line.eol.as_str());
        }

        if file_hits > 0 {
            if !vault.write_text(path, &rebuilt, ChangeSource::User) {
                return Err(RpcError::io(vault.error_string().to_string()));
            }
            if let Some(session) = sessions.get_mut(path) {
                session.sync_from_source(&rebuilt);
            }
            replaced_count += file_hits;
            modified_pages += 1;
        }
    }

    if modified_pages > 0 {
        sync_vault_events(vault, index);
        index.flush_search();
    }

    Ok(ReplaceApplyResult {
        replaced_count,
        modified_pages,
    })
}

fn compile_replace_regex(
    find: &str,
    case_sensitive: bool,
    use_regex: bool,
) -> Result<Option<Regex>, RpcError> {
    if find.is_empty() {
        return Ok(None);
    }
    let raw = if use_regex {
        find.to_string()
    } else {
        fancy_regex::escape(find).into_owned()
    };
    let pattern = if case_sensitive {
        raw
    } else {
        format!("(?i){raw}")
    };
    RegexBuilder::new(&pattern)
        .backtrack_limit(BACKTRACK_LIMIT)
        .build()
        .map(Some)
        .map_err(|err| RpcError::invalid_params(format!("Invalid regular expression: {err}")))
}

fn replace_in_line(
    line: &str,
    re: &Regex,
    replacement: &str,
    expand_captures: bool,
) -> Result<(usize, String), RpcError> {
    let mut out = String::new();
    let mut last = 0usize;
    let mut count = 0usize;

    for caps_res in re.captures_iter(line) {
        let caps = caps_res
            .map_err(|err| RpcError::invalid_params(format!("Regex evaluation error: {err}")))?;
        let Some(m) = caps.get(0) else {
            continue;
        };
        if m.start() < last || (m.start() == m.end() && !expand_captures) {
            continue;
        }
        out.push_str(&line[last..m.start()]);
        if expand_captures {
            out.push_str(&expand_regex_replacement(replacement, &caps, line));
        } else {
            out.push_str(replacement);
        }
        last = m.end();
        count += 1;
    }

    if count == 0 {
        Ok((0, line.to_string()))
    } else {
        out.push_str(&line[last..]);
        Ok((count, out))
    }
}

fn expand_regex_replacement(replacement: &str, caps: &Captures<'_, str>, line: &str) -> String {
    if !replacement.contains('$') {
        return replacement.to_string();
    }
    let groups = caps.len().saturating_sub(1);
    let full = caps.get(0);
    let chars: Vec<char> = replacement.chars().collect();
    let mut out = String::with_capacity(replacement.len());
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        if c != '$' || i + 1 >= chars.len() {
            out.push(c);
            i += 1;
            continue;
        }
        match chars[i + 1] {
            '$' => {
                out.push('$');
                i += 2;
            }
            '&' => {
                if let Some(m) = full {
                    out.push_str(m.as_str());
                }
                i += 2;
            }
            '`' => {
                if let Some(m) = full {
                    out.push_str(&line[..m.start()]);
                }
                i += 2;
            }
            '\'' => {
                if let Some(m) = full {
                    out.push_str(&line[m.end()..]);
                }
                i += 2;
            }
            d if d.is_ascii_digit() => {
                let first = (d as u8 - b'0') as usize;
                let two = chars
                    .get(i + 2)
                    .filter(|ch| ch.is_ascii_digit())
                    .map(|&ch| first * 10 + (ch as u8 - b'0') as usize);
                if let Some(two) = two
                    && (1..=groups).contains(&two)
                {
                    if let Some(g) = caps.get(two) {
                        out.push_str(g.as_str());
                    }
                    i += 3;
                    continue;
                }
                if (1..=groups).contains(&first) {
                    if let Some(g) = caps.get(first) {
                        out.push_str(g.as_str());
                    }
                    i += 2;
                } else {
                    out.push(c);
                    i += 1;
                }
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }

    out
}

// ---- Attachments Gallery (`attachments.list`) ---------------------------------------------------

/// List non-Markdown attachments discovered from `VaultIndex::attachments()` and `Vault::files()`,
/// enriched with real referencing pages via `VaultIndex::backlinks()`, size, timestamps, PDF page
/// counts, and optional OCR snippets.
pub fn list_attachments(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &AttachmentsListParams,
    ctx: &ViewContext,
) -> AttachmentsListResult {
    let filter_kind = params.kind.unwrap_or(AttachmentFilterKind::All);
    let folded_query = params
        .query
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(fold_key);

    let mut stats_by_path: HashMap<String, FileStat> = HashMap::new();
    let mut candidate_paths: BTreeSet<String> = BTreeSet::new();

    for stat in vault.files() {
        candidate_paths.insert(stat.path.clone());
        stats_by_path.insert(stat.path.clone(), stat);
    }
    for indexed in index.attachments().iter() {
        candidate_paths.insert(indexed.to_string());
    }

    let mut items = Vec::new();
    let mut total_bytes = 0u64;

    for path in candidate_paths {
        if paths::is_markdown(&path)
            || is_canvas_path(&path)
            || is_encrypted_note_path(&path)
            || is_any_conflict_copy(&path)
        {
            continue;
        }

        let kind = classify_attachment_kind(&path);
        if !matches_attachment_filter(kind, filter_kind) {
            continue;
        }

        let name = paths::basename(&path).to_string();
        let stat = stats_by_path.get(&path);
        let size_bytes = stat.map_or(0, |s| u64::try_from(s.size).unwrap_or(0));
        let updated_at = stat.map_or_else(String::new, |s| {
            format_updated_at(s.mtime, ctx.today, &ctx.tz, ctx.language)
        });

        let referenced_by = collect_attachment_references(index, &path);
        let page_count = if kind == AttachmentKind::Pdf && size_bytes <= MAX_PDF_SCAN_BYTES {
            vault
                .read_binary(&path)
                .and_then(|bytes| estimate_pdf_page_count(&bytes))
        } else {
            None
        };
        let ocr_snippet = load_ocr_snippet(vault, &path);

        if let Some(q) = &folded_query {
            let ref_titles: String = referenced_by
                .iter()
                .map(|r| r.page_title.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let hay = fold_key(&format!(
                "{name} {path} {} {ref_titles}",
                ocr_snippet.as_deref().unwrap_or("")
            ));
            if !hay.contains(q.as_str()) {
                continue;
            }
        }

        total_bytes = total_bytes.saturating_add(size_bytes);
        items.push(AttachmentItem {
            id: format!("att-{}", fnv1a64_hex(path.as_bytes())),
            path,
            name,
            kind,
            size_bytes,
            updated_at,
            referenced_by,
            preview_url: None,
            page_count,
            ocr_snippet,
        });
    }

    AttachmentsListResult { items, total_bytes }
}

fn classify_attachment_kind(path: &str) -> AttachmentKind {
    if paths::is_picture_path(path) {
        AttachmentKind::Image
    } else if paths::is_pdf_path(path) {
        AttachmentKind::Pdf
    } else if paths::is_audio_path(path) {
        AttachmentKind::Audio
    } else {
        AttachmentKind::Other
    }
}

fn matches_attachment_filter(kind: AttachmentKind, filter: AttachmentFilterKind) -> bool {
    match filter {
        AttachmentFilterKind::All => true,
        AttachmentFilterKind::Image => kind == AttachmentKind::Image,
        AttachmentFilterKind::Pdf => kind == AttachmentKind::Pdf,
        AttachmentFilterKind::Audio => kind == AttachmentKind::Audio,
        AttachmentFilterKind::Other => kind == AttachmentKind::Other,
    }
}

fn collect_attachment_references(index: &VaultIndex, path: &str) -> Vec<AttachmentReference> {
    let mut seen = HashSet::new();
    let mut refs = Vec::new();
    for bl in index.backlinks(path) {
        let src = bl.path.as_ref();
        if !seen.insert(src.to_string()) {
            continue;
        }
        let page_title = index
            .note(src)
            .map(|n| n.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| paths::page_title(src).to_string());
        refs.push(AttachmentReference {
            page_id: src.to_string(),
            page_title,
        });
    }
    refs
}

fn estimate_pdf_page_count(bytes: &[u8]) -> Option<usize> {
    if !bytes.starts_with(b"%PDF-") {
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    let mut pages = 0usize;
    let mut rest = text.as_ref();
    while let Some(pos) = rest.find("/Type") {
        let after_type = rest[pos + 5..].trim_start();
        if let Some(after_page) = after_type.strip_prefix("/Page") {
            let next_is_ident = after_page
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic());
            if !next_is_ident {
                pages += 1;
            }
        }
        rest = &rest[pos + 5..];
    }
    (pages > 0).then_some(pages)
}

fn load_ocr_snippet(vault: &Vault, path: &str) -> Option<String> {
    let key = format!("{OCR_SNIPPET_PREFIX}{path}");
    vault
        .store_ref()
        .get(&key)
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

// ---- App Lock / Vault Encryption (`lock.*`) -----------------------------------------------------

/// Detect whether the currently open vault contains `.mdenc` encrypted notes, inline Meld Encrypt
/// fragments, or a `.brulion/encrypted` marker.
pub fn detect_encrypted_vault(fs: &dyn VaultFs, vault: &Vault, index: &VaultIndex) -> bool {
    if vault
        .files()
        .iter()
        .any(|f| is_encrypted_note_path(&f.path))
    {
        return true;
    }

    let root = vault.root_path().trim_end_matches('/');
    let marker = if root.is_empty() {
        "/.brulion/encrypted".to_string()
    } else {
        format!("{root}/.brulion/encrypted")
    };
    if fs.metadata(&marker).is_some_and(|m| m.exists()) {
        return true;
    }

    for path in index.paths().iter() {
        if let Some(content) = index.content(path)
            && may_contain_encrypted(&content)
            && !find_encrypted_fragments(&content).is_empty()
        {
            return true;
        }
    }

    false
}

// ---- Notification Center (`notifications.*`) ----------------------------------------------------

/// Read-only shell inputs used to assemble the live notification feed.
#[derive(Debug)]
pub struct NotificationFeedContext<'a> {
    pub planning: &'a PlanningContext,
    pub agent_threads: &'a [AgentThread],
    pub runtime_notifications: &'a [NotificationItem],
    pub read_ids: &'a HashSet<String>,
}

/// Build the live `notifications.list` feed combining upcoming `brulion-reminders` entries,
/// detected sync conflict files, waiting/failed agent threads, and recorded runtime events.
pub fn build_notifications_list(
    open_vault: Option<(&mut Vault, &VaultIndex)>,
    feed: &NotificationFeedContext<'_>,
) -> NotificationsListResult {
    let planning = feed.planning;
    let today = planning.now_local.date();
    let locale = planning.language.to_dates_locale();
    let mut items = Vec::new();

    if let Some((vault, index)) = open_vault {
        if let Some(now_zoned) = local(planning.now_local, &planning.tz) {
            let upcoming = upcoming_notifications(index, &now_zoned, 7, 16, locale);
            for rem in upcoming.notifications {
                let id = format!("notif-rem-{}", rem.id);
                let timestamp = if rem.at.date() == today {
                    clock_time(rem.at.time())
                } else {
                    format!(
                        "{} {}",
                        format_date_short(rem.at.date(), locale, Some(i32::from(today.year()))),
                        clock_time(rem.at.time())
                    )
                };
                let read = feed.read_ids.contains(&id);
                items.push(NotificationItem {
                    id,
                    kind: NotificationKind::Reminder,
                    title: rem.title,
                    body: rem.body,
                    timestamp,
                    read,
                    target: Some(NavigateTarget::page(rem.path)),
                });
            }
        }

        let view_ctx = ViewContext {
            today,
            tz: planning.tz.clone(),
            language: planning.language,
        };
        let now_ms = local(planning.now_local, &planning.tz)
            .map_or(0, |now| now.timestamp().as_millisecond());
        let conflict_list = list_conflicts(vault, &view_ctx, now_ms);
        for conflict in conflict_list.conflicts {
            let id = format!("notif-conflict-{}", fnv1a64_hex(conflict.id.as_bytes()));
            let title = match planning.language {
                UiLanguage::Pl => format!("Konflikt synchronizacji: {}", conflict.path),
                UiLanguage::En => format!("Sync conflict: {}", conflict.path),
                UiLanguage::De => format!("Synchronisationskonflikt: {}", conflict.path),
            };
            let body = match planning.language {
                UiLanguage::Pl => format!("Wykryto plik konfliktu ({})", conflict.id),
                UiLanguage::En => format!("Detected conflict file ({})", conflict.id),
                UiLanguage::De => format!("Konfliktdatei erkannt ({})", conflict.id),
            };
            let timestamp = if conflict.remote_updated_at.is_empty() {
                clock_time(planning.now_local.time())
            } else {
                conflict.remote_updated_at
            };
            let read = feed.read_ids.contains(&id);
            let target = if is_comment_file_path(&conflict.path) {
                NavigateTarget::destination(DestinationKind::Settings)
            } else {
                NavigateTarget::page(conflict.path)
            };
            items.push(NotificationItem {
                id,
                kind: NotificationKind::Sync,
                title,
                body,
                timestamp,
                read,
                target: Some(target),
            });
        }
    }

    for thread in feed.agent_threads {
        if !matches!(
            thread.state,
            AgentThreadState::Waiting | AgentThreadState::Failed
        ) {
            continue;
        }
        let id = format!("notif-agent-{}", thread.id);
        let body = match (thread.state, planning.language) {
            (AgentThreadState::Waiting, UiLanguage::Pl) => {
                "Wątek agenta oczekuje na zatwierdzenie".to_string()
            }
            (AgentThreadState::Waiting, UiLanguage::En) => {
                "Agent thread is waiting for approval".to_string()
            }
            (AgentThreadState::Waiting, UiLanguage::De) => {
                "Agent-Thread wartet auf Freigabe".to_string()
            }
            (_, UiLanguage::Pl) => "Wątek agenta zakończył się błędem".to_string(),
            (_, UiLanguage::En) => "Agent thread encountered an error".to_string(),
            (_, UiLanguage::De) => "Agent-Thread wurde mit Fehler beendet".to_string(),
        };
        let mut target = NavigateTarget::destination(DestinationKind::Agents);
        target.thread_id = Some(thread.id.clone());
        let read = feed.read_ids.contains(&id);
        items.push(NotificationItem {
            id,
            kind: NotificationKind::Agent,
            title: thread.title.clone(),
            body,
            timestamp: thread.updated_ago.clone(),
            read,
            target: Some(target),
        });
    }

    for rt in feed.runtime_notifications.iter().rev() {
        let mut item = rt.clone();
        if feed.read_ids.contains(&item.id) {
            item.read = true;
        }
        items.push(item);
    }

    let unread_count = items.iter().filter(|item| !item.read).count();
    NotificationsListResult {
        unread_count,
        items,
    }
}
