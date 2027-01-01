//! Search, tags, graph, replace, canvas, drawings, bases, properties, bookmarks, snippets, hotkeys, workspaces, QR, and I/O RPC handlers.

use std::sync::Arc;

use serde_json::Value as JsonValue;

use crate::attachment_search::AttachmentTextSearch;
use crate::editor_extras::{
    import_excalidraw_drawing, list_drawings, read_drawing_scene, save_drawing_scene,
};
use crate::methods::rpc_method;
use crate::obsidian_features::{
    build_enhanced_graph_data, convert_vault_format, delete_snippet, evaluate_base_request,
    list_bases, list_bookmarks, list_hotkeys, list_snippets, list_vault_properties,
    list_workspaces, manage_vault_properties, reset_all_hotkeys, run_notebook_search,
    save_base_cells, save_base_or_row_edit, save_bookmarks, save_graph_config, save_snippet,
    save_workspace, set_hotkey, toggle_snippet,
};
use crate::protocol::{
    AttachmentsListParams, BasesEvaluateParams, BasesSaveCellsParams, BasesSaveParams,
    BookmarksSaveParams, CanvasFileChange, CanvasReadParams, CanvasSaveParams,
    DrawingImportExcalidrawParams, DrawingReadParams, DrawingSaveParams, FormatConvertParams,
    GraphDataParams, GraphSaveConfigParams, HotkeysSetParams, IoAnalyzeCsvParams,
    IoExportPageParams, IoExportPlanParams, IoImportFilesParams, PropertiesManageParams,
    QrEncodeParams, QrReceiveParams, ReplaceApplyParams, ReplacePreviewParams, ReplaceUndoParams,
    RpcError, SearchDeleteParams, SearchQueryParams, SearchSaveParams, ShellEvent,
    SnippetsDeleteParams, SnippetsSaveParams, SnippetsToggleParams, TagsBlocksParams,
    TagsRenameParams, TagsRenameResult, VaultChangeReason, WorkspacesSaveParams,
};
use crate::views::{build_io_export_plan, build_io_formats, build_tags_list};
use crate::workspace_tools::{
    ReplaceUndo, apply_replace, list_attachments, list_canvas_documents, preview_replace,
    read_canvas_document, save_canvas_document, undo_replace,
};

use super::*;

impl AppShell {
    pub(super) fn dispatch_workspace_features(
        &mut self,
        method: &str,
        params: JsonValue,
    ) -> Result<JsonValue, RpcError> {
        match method {
            "search.query" => {
                let p: SearchQueryParams = parse_params::<rpc_method::SearchQuery>(method, params)?;
                let language = self.settings.language;
                let fs = Arc::clone(&self.fs);
                let clock = Arc::clone(&self.clock);
                let has_data_folder = self.device_state.is_some();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::SearchQuery>(
                    method,
                    run_notebook_search(
                        &mut open.vault,
                        &open.index,
                        &mut open.attachments,
                        |vault| {
                            let cache_dir = has_data_folder
                                .then(|| attachment_cache_dir(vault))
                                .flatten();
                            AttachmentTextSearch::new(fs, clock, vault, cache_dir)
                        },
                        &p,
                        language,
                    )?,
                )
            }
            "tags.list" => {
                let open = self.require_vault()?;
                reply::<rpc_method::TagsList>(method, build_tags_list(&open.index))
            }
            "graph.data" => {
                let p: GraphDataParams =
                    parse_optional_params::<rpc_method::GraphData>(method, params)?;
                let today = self.clock.now_local().date();
                let fs = Arc::clone(&self.fs);
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::GraphData>(
                    method,
                    build_enhanced_graph_data(fs.as_ref(), &mut open.vault, &open.index, &p, today),
                )
            }
            "io.formats" => {
                let mut formats = build_io_formats(self.settings.language);
                let profile = self.plugins_profile_get_impl(
                    &crate::protocol::PluginsProfileScopeParams::default(),
                );
                let (plugin_importers, plugin_exporters) =
                    crate::plugin_seams::build_plugin_io_formats(&profile.seams);
                formats.import_formats.extend(plugin_importers);
                formats.export_formats.extend(plugin_exporters);
                reply::<rpc_method::IoFormats>(method, formats)
            }
            "io.exportPlan" => {
                let p: IoExportPlanParams =
                    parse_params::<rpc_method::IoExportPlan>(method, params)?;
                let today = self.clock.now_local().date();
                let language = self.settings.language;
                let open = self.require_vault()?;
                reply::<rpc_method::IoExportPlan>(
                    method,
                    build_io_export_plan(
                        &open.vault,
                        &open.index,
                        &open.name,
                        &p,
                        today,
                        language,
                    )?,
                )
            }
            "canvas.read" => {
                let p: CanvasReadParams = parse_params::<rpc_method::CanvasRead>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::CanvasRead>(
                    method,
                    read_canvas_document(&mut open.vault, &p.canvas_id)?,
                )
            }
            "canvas.save" => {
                let p: CanvasSaveParams = parse_params::<rpc_method::CanvasSave>(method, params)?;
                self.require_notebook(p.vault_path.as_deref())?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let saved = save_canvas_document(&mut open.vault, &mut open.index, &p)?;
                let vault_path = open.vault.root_path().to_string();
                if saved.change != CanvasFileChange::None {
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: if p.from_view && saved.change == CanvasFileChange::Changed {
                            VaultChangeReason::Canvas
                        } else {
                            VaultChangeReason::Pages
                        },
                    });
                }
                reply::<rpc_method::CanvasSave>(method, saved)
            }
            "replace.preview" => {
                let p: ReplacePreviewParams =
                    parse_params::<rpc_method::ReplacePreview>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::ReplacePreview>(
                    method,
                    preview_replace(&mut open.vault, &open.index, &p)?,
                )
            }
            "replace.apply" => {
                let p: ReplaceApplyParams =
                    parse_params::<rpc_method::ReplaceApply>(method, params)?;
                let (mut result, written, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let (res, written) = apply_replace(
                        &mut open.vault,
                        &mut open.index,
                        &mut self.sessions,
                        &p,
                        self.replace_undo_limit,
                    )?;
                    if res.modified_pages > 0 {
                        open.stats_cache.mark_reconcile();
                    }
                    (res, written, open.vault.root_path().to_string())
                };
                if result.modified_pages > 0 {
                    // Only the last replace is undone; without `written` it was too large.
                    self.replace_undo = None;
                    if !written.is_empty() {
                        let token = self.next_unique_id("replace");
                        result.undo_token = Some(token.clone());
                        self.replace_undo = Some(ReplaceUndo::new(token, written));
                    }
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::ReplaceApply>(method, result)
            }
            "replace.undo" => {
                let p: ReplaceUndoParams = parse_params::<rpc_method::ReplaceUndo>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let undo = self
                    .replace_undo
                    .as_mut()
                    .filter(|undo| undo.token() == p.token)
                    .ok_or_else(|| RpcError::not_found("This replace can no longer be undone"))?;
                let result =
                    undo_replace(&mut open.vault, &mut open.index, &mut self.sessions, undo);
                let vault_path = open.vault.root_path().to_string();
                if undo.is_empty() {
                    self.replace_undo = None;
                }
                if result.restored_pages > 0 {
                    open.stats_cache.mark_reconcile();
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::ReplaceUndo>(method, result)
            }
            "attachments.list" => {
                let p: AttachmentsListParams =
                    parse_optional_params::<rpc_method::AttachmentsList>(method, params)?;
                let ctx = self.view_context();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::AttachmentsList>(
                    method,
                    list_attachments(&mut open.vault, &open.index, &p, &ctx),
                )
            }
            "drawing.list" => {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::DrawingList>(method, list_drawings(&mut open.vault))
            }
            "drawing.read" => {
                let p: DrawingReadParams = parse_params::<rpc_method::DrawingRead>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let bases = &mut self.drawing_bases;
                let scene = read_drawing_scene(&mut open.vault, &open.index, bases, &p)?;
                reply::<rpc_method::DrawingRead>(method, scene)
            }
            "drawing.save" => {
                let p: DrawingSaveParams = parse_params::<rpc_method::DrawingSave>(method, params)?;
                self.require_notebook(p.vault_path.as_deref())?;
                let now_ms = self.clock.now_utc_ms();
                let (result, inserted_page, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let (res, inserted) = save_drawing_scene(
                        &mut open.vault,
                        &mut open.index,
                        &mut self.drawing_bases,
                        &p,
                        now_ms,
                    )?;
                    (res, inserted, open.vault.root_path().to_string())
                };
                if let Some(page_id) = inserted_page
                    && let Some(open) = self.open.as_mut()
                    && let Some(updated_text) = open.vault.read_text(&page_id)
                    && let Some(session) = self.sessions.get_mut(&page_id)
                {
                    session.sync_from_source(&updated_text);
                }
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::DrawingSave>(method, result)
            }
            "drawing.importExcalidraw" => {
                let p: DrawingImportExcalidrawParams =
                    parse_params::<rpc_method::DrawingImportExcalidraw>(method, params)?;
                let now_ms = self.clock.now_utc_ms();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res =
                        import_excalidraw_drawing(&mut open.vault, &mut open.index, &p, now_ms)?;
                    (res, open.vault.root_path().to_string())
                };
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::DrawingImportExcalidraw>(method, result)
            }
            "canvas.list" => {
                let ctx = self.view_context();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::CanvasList>(
                    method,
                    list_canvas_documents(&mut open.vault, &ctx),
                )
            }
            "bases.list" => {
                let ctx = self.view_context();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::BasesList>(method, list_bases(&mut open.vault, &ctx))
            }
            "bases.evaluate" => {
                let p: BasesEvaluateParams =
                    parse_optional_params::<rpc_method::BasesEvaluate>(method, params)?;
                let now = self.clock.now_local();
                let tz = self.time_zone.clone();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::BasesEvaluate>(
                    method,
                    evaluate_base_request(&mut open.vault, &open.index, &p, now, tz)?,
                )
            }
            "bases.save" => {
                let p: BasesSaveParams = parse_params::<rpc_method::BasesSave>(method, params)?;
                let today = self.clock.now_local().date();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = save_base_or_row_edit(&mut open.vault, &mut open.index, &p, today)?;
                    (res, open.vault.root_path().to_string())
                };
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::BasesSave>(method, result)
            }
            "bases.saveCells" => {
                let p: BasesSaveCellsParams =
                    parse_params::<rpc_method::BasesSaveCells>(method, params)?;
                let today = self.clock.now_local().date();
                let (result, written_pages, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let (res, written) = save_base_cells(&mut open.vault, &p, today);
                    if !written.is_empty() {
                        open.sync_events();
                    }
                    (res, written, open.vault.root_path().to_string())
                };
                for (norm_path, content) in written_pages {
                    if let Some(session) = self.sessions.get_mut(&norm_path) {
                        session.sync_from_source(&content);
                    }
                }
                if result.modified_pages > 0 {
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::BasesSaveCells>(method, result)
            }
            "properties.list" => {
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::PropertiesList>(
                    method,
                    list_vault_properties(fs.as_ref(), &open.vault, &open.index),
                )
            }
            "properties.manage" => {
                let p: PropertiesManageParams =
                    parse_params::<rpc_method::PropertiesManage>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res =
                        manage_vault_properties(fs.as_ref(), &mut open.vault, &mut open.index, &p)?;
                    (res, open.vault.root_path().to_string())
                };
                if result.modified_pages > 0 {
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::PropertiesManage>(method, result)
            }
            "bookmarks.list" => {
                let fs = Arc::clone(&self.fs);
                let lang = self.settings.language;
                let open = self.require_vault()?;
                reply::<rpc_method::BookmarksList>(
                    method,
                    list_bookmarks(fs.as_ref(), &open.vault, lang)?,
                )
            }
            "bookmarks.save" => {
                let p: BookmarksSaveParams =
                    parse_params::<rpc_method::BookmarksSave>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let lang = self.settings.language;
                let open = self.require_vault()?;
                reply::<rpc_method::BookmarksSave>(
                    method,
                    save_bookmarks(fs.as_ref(), &open.vault, &p, lang)?,
                )
            }
            "snippets.list" => {
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::SnippetsList>(method, list_snippets(fs.as_ref(), &open.vault))
            }
            "snippets.save" => {
                let p: SnippetsSaveParams =
                    parse_params::<rpc_method::SnippetsSave>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::SnippetsSave>(
                    method,
                    save_snippet(fs.as_ref(), &open.vault, &p)?,
                )
            }
            "snippets.toggle" => {
                let p: SnippetsToggleParams =
                    parse_params::<rpc_method::SnippetsToggle>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::SnippetsToggle>(
                    method,
                    toggle_snippet(fs.as_ref(), &open.vault, &p)?,
                )
            }
            "snippets.delete" => {
                let p: SnippetsDeleteParams =
                    parse_params::<rpc_method::SnippetsDelete>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::SnippetsDelete>(
                    method,
                    delete_snippet(fs.as_ref(), &open.vault, &p)?,
                )
            }
            "hotkeys.list" => {
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::HotkeysList>(method, list_hotkeys(fs.as_ref(), &open.vault))
            }
            "hotkeys.set" => {
                let p: HotkeysSetParams = parse_params::<rpc_method::HotkeysSet>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::HotkeysSet>(method, set_hotkey(fs.as_ref(), &open.vault, &p)?)
            }
            "hotkeys.resetAll" => {
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::HotkeysResetAll>(
                    method,
                    reset_all_hotkeys(fs.as_ref(), &open.vault)?,
                )
            }
            "workspaces.list" => {
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::WorkspacesList>(
                    method,
                    list_workspaces(fs.as_ref(), &open.vault),
                )
            }
            "workspaces.save" => {
                let p: WorkspacesSaveParams =
                    parse_params::<rpc_method::WorkspacesSave>(method, params)?;
                let now = self.clock.now_local();
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::WorkspacesSave>(
                    method,
                    save_workspace(fs.as_ref(), &open.vault, &p, now)?,
                )
            }
            "graph.saveConfig" => {
                let p: GraphSaveConfigParams =
                    parse_params::<rpc_method::GraphSaveConfig>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::GraphSaveConfig>(
                    method,
                    save_graph_config(fs.as_ref(), &open.vault, &p.config)?,
                )
            }
            "format.convert" => {
                let p: FormatConvertParams =
                    parse_optional_params::<rpc_method::FormatConvert>(method, params)?;
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = convert_vault_format(&mut open.vault, &mut open.index, &p)?;
                    (res, open.vault.root_path().to_string())
                };
                if !result.dry_run && result.modified_pages > 0 {
                    self.sessions.clear();
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::FormatConvert>(method, result)
            }
            "qr.encode" => {
                let p: QrEncodeParams = parse_params::<rpc_method::QrEncode>(method, params)?;
                reply::<rpc_method::QrEncode>(method, crate::io_bridge::encode_arbitrary_qr(&p)?)
            }
            "qr.receive" => {
                let p: QrReceiveParams = parse_params::<rpc_method::QrReceive>(method, params)?;
                let ctx = self.planning_context();
                let mut notes = self.open_notes()?;
                let vault_path = notes.vault.root_path().to_string();
                let result = crate::io_bridge::receive_qr_into_vault(&mut notes, &p, &ctx)?;
                let warning = notes.warning;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                self.warn(warning);
                reply::<rpc_method::QrReceive>(method, result)
            }
            "io.analyzeCsv" => {
                let p: IoAnalyzeCsvParams =
                    parse_params::<rpc_method::IoAnalyzeCsv>(method, params)?;
                reply::<rpc_method::IoAnalyzeCsv>(
                    method,
                    crate::io_bridge::analyze_csv_memory(&p, &self.time_zone)?,
                )
            }
            "io.importFiles" => {
                let p: IoImportFilesParams =
                    parse_params::<rpc_method::IoImportFiles>(method, params)?;
                let tz = self.time_zone.clone();
                let (result, vault_path) = if p.importer_id.trim().starts_with("plugin:") {
                    let fs = Arc::clone(&self.fs);
                    let clock = Arc::clone(&self.clock);
                    let lang = self.settings.language;
                    let restricted = self.restricted_mode;
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = crate::plugin_seams::import_via_plugin_seam(
                        &mut self.ext_runtime,
                        fs,
                        clock,
                        tz,
                        &mut open.vault,
                        &mut open.index,
                        &self.extension_enabled,
                        restricted,
                        &p,
                        lang,
                    )?;
                    (res, open.vault.root_path().to_string())
                } else {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = crate::io_bridge::import_memory_files(
                        &mut open.vault,
                        &mut open.index,
                        &p,
                        &tz,
                    )?;
                    (res, open.vault.root_path().to_string())
                };
                if !result.dry_run && (result.imported_pages > 0 || result.imported_assets > 0) {
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::IoImportFiles>(method, result)
            }
            "io.exportPage" => {
                let p: IoExportPageParams =
                    parse_params::<rpc_method::IoExportPage>(method, params)?;
                if p.format.trim().starts_with("plugin:") {
                    let fs = Arc::clone(&self.fs);
                    let clock = Arc::clone(&self.clock);
                    let tz = self.time_zone.clone();
                    let lang = self.settings.language;
                    let restricted = self.restricted_mode;
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = crate::plugin_seams::export_via_plugin_seam(
                        &mut self.ext_runtime,
                        fs,
                        clock,
                        tz,
                        &mut open.vault,
                        &open.index,
                        &self.extension_enabled,
                        restricted,
                        &p,
                        lang,
                    )?;
                    reply::<rpc_method::IoExportPage>(method, res)
                } else {
                    let now_local = self.clock.now_local();
                    let tag_styles = crate::ext_overlay::overlay_tag_styles(
                        &self.current_extension_overlay(false).tag_styles,
                    );
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    reply::<rpc_method::IoExportPage>(
                        method,
                        crate::io_bridge::export_single_page(
                            &mut open.vault,
                            &p,
                            now_local,
                            tag_styles,
                        )?,
                    )
                }
            }
            "tags.rename" => {
                let p: TagsRenameParams = parse_params::<rpc_method::TagsRename>(method, params)?;
                let (updated_pages, replacements, tags, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let (updated_pages, replacements) = crate::editor_views_m6b::rename_vault_tag(
                        &mut open.vault,
                        &mut open.index,
                        &p.old_tag,
                        &p.new_tag,
                    )?;
                    open.sync_events();
                    open.index.flush_search();
                    for (path, session) in &mut self.sessions {
                        if let Some(fresh) = open.vault.read_text(path) {
                            session.sync_from_source(&fresh);
                        }
                    }
                    let tags = build_tags_list(&open.index).tags;
                    (
                        updated_pages,
                        replacements,
                        tags,
                        open.vault.root_path().to_string(),
                    )
                };
                if updated_pages > 0 {
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::TagsRename>(
                    method,
                    TagsRenameResult {
                        updated_pages,
                        replacements,
                        tags,
                    },
                )
            }
            "tags.blocks" => {
                let p: TagsBlocksParams = parse_params::<rpc_method::TagsBlocks>(method, params)?;
                let open = self.require_vault()?;
                reply::<rpc_method::TagsBlocks>(
                    method,
                    crate::editor_views_m6b::list_tag_blocks(
                        &open.index,
                        &p.tag,
                        p.limit.unwrap_or(50),
                        p.offset.unwrap_or(0),
                    ),
                )
            }
            "search.savedList" => {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::SearchSavedList>(
                    method,
                    crate::editor_views_m6b::load_saved_searches(&mut open.vault),
                )
            }
            "search.save" => {
                let p: SearchSaveParams = parse_params::<rpc_method::SearchSave>(method, params)?;
                let today_iso = brulion_dates::iso_date(self.clock.now_local().date());
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::SearchSave>(
                    method,
                    crate::editor_views_m6b::save_saved_search(&mut open.vault, &p, &today_iso)?,
                )
            }
            "search.delete" => {
                let p: SearchDeleteParams =
                    parse_params::<rpc_method::SearchDelete>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::SearchDelete>(
                    method,
                    crate::editor_views_m6b::delete_saved_search(&mut open.vault, &p.id)?,
                )
            }
            _ => Err(RpcError::unknown_method(method)),
        }
    }
}

#[cfg(test)]
mod tests {
    use brulion_host::testing::FixedClock;
    use brulion_vault::MemFs;
    use jiff::civil::date;
    use serde_json::json;

    use super::*;
    use crate::protocol::{HistoryListResult, ReplaceApplyResult};

    /// A replace of more text than the app keeps in memory: everything is written, no Undo is
    /// offered (nor the one of the replace before it), and the History has the old versions.
    #[test]
    fn a_replace_over_the_limit_offers_no_undo_and_leaves_the_old_texts_in_the_history() {
        let fs = MemFs::new();
        fs.mkdir_p("/v");
        let notes = ["Pierwsza.md", "Druga.md", "Trzecia.md"];
        for note in notes {
            fs.write_file(&format!("/v/{note}"), "- kot: źdźbło\n".as_bytes(), None);
        }
        let mut shell = AppShell::new(
            Arc::new(fs.clone()),
            Arc::new(FixedClock::new(
                date(2026, 12, 22).at(9, 0, 0, 0),
                1_797_930_000_000,
            )),
            ShellConfig {
                vault_path: Some("/v".to_owned()),
                time_zone: TimeZone::UTC,
                ..ShellConfig::default()
            },
        );
        let replace = |shell: &mut AppShell, find: &str, with: &str| -> ReplaceApplyResult {
            let answer = shell
                .handle_rpc("replace.apply", json!({ "find": find, "replace": with }))
                .expect("replace.apply");
            serde_json::from_value(answer).expect("a result")
        };
        let texts = |a: &str, b: &str| {
            notes.len() * (format!("- {a}: źdźbło\n").len() + format!("- {b}: źdźbło\n").len())
        };
        shell.replace_undo_limit = texts("kot", "jeż");
        let fits = replace(&mut shell, "kot", "jeż");
        assert_eq!(fits.modified_pages, 3);
        let token = fits.undo_token.expect("an undo at the limit");

        shell.replace_undo_limit = texts("jeż", "ryś") - 1;
        let over = replace(&mut shell, "jeż", "ryś");
        assert_eq!((over.modified_pages, over.undo_token), (3, None));
        assert!(over.changed.is_empty() && over.failed.is_empty());
        for note in notes {
            let text = fs.file(&format!("/v/{note}")).expect("the note");
            assert_eq!(text, "- ryś: źdźbło\n".as_bytes(), "{note}");
            let answer = shell
                .handle_rpc("history.list", json!({ "pageId": note }))
                .expect("history.list");
            let history: HistoryListResult = serde_json::from_value(answer).expect("a list");
            let versions: Vec<String> = history
                .entries
                .iter()
                .map(|entry| {
                    let params = json!({ "pageId": note, "snapshotId": entry.id });
                    let read = shell
                        .handle_rpc("history.read", params)
                        .expect("history.read");
                    read["content"].as_str().expect("content").to_owned()
                })
                .collect();
            assert!(
                versions.contains(&"- jeż: źdźbło\n".to_owned()),
                "{note}: {versions:?}"
            );
        }
        let gone = shell
            .handle_rpc("replace.undo", json!({ "token": token }))
            .expect_err("the replace before the last one");
        assert_eq!(gone.code, "not_found");
    }
}
