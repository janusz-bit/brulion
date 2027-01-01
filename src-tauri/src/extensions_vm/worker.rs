//! Dedicated VM worker thread actor (`Send + Sync` Tauri managed state) and gym catalog search.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;

use brulion_app_shell::{
    ExtensionAppOverlayDto, ExtensionContributionDto, GymExercisesParams, GymExercisesResult,
    PluginDocsListResult, PluginDocsReadResult, RuntimeInspectResult, UiLanguage,
    search_gym_exercises,
};
use brulion_extensions::VariantMap;
use brulion_extensions::appapi::Contribution;
use brulion_extensions::builtin::builtin_extensions;
use brulion_wasm_plugins::WasmEngine;
use serde_json::Value as JsonValue;
use tauri::{AppHandle, Manager, Runtime};

use crate::extension_timers::ExtTimersEventDto;
use crate::paths::normalize_root_str;
use crate::reactions::{ReactionFeed, VmReport};

use super::EnabledMap;
use super::app_bridge::TauriAppHostBridge;
use super::calls::{CallStep, ReactionRound};
use super::convert::{builtin_description, builtin_name, normalize_locale};
use super::dto::{
    EphemeralApproveOutcome, EphemeralExportResultDto, ExtConsoleResultDto, ExtMacroEvalResultDto,
    ExtViewResultDto, ExtVmListDto, ExtensionRuntimeDto, LiveExtensionSnapshot, LiveLoadOutcome,
    LiveReloadResultDto, LiveUnloadResultDto,
};
use super::policy::builtin_enabled;
use super::session::{LiveRegistryState, SharedVmState, VmNotebook, VmSession};

// ---------------------------------------------------------------------------
// Dedicated VM Worker Actor (Send + Sync Tauri Managed State)
// ---------------------------------------------------------------------------

pub(super) fn luau_contribution_to_dto(
    ext_id: &str,
    ext_title: &str,
    c: &Contribution,
) -> ExtensionContributionDto {
    let (action_kind, target) = if !c.command.is_empty() {
        (Some("command".to_owned()), Some(c.command.clone()))
    } else if !c.view.is_empty() {
        (Some("view".to_owned()), Some(c.view.clone()))
    } else if !c.page.is_empty() {
        (Some("page".to_owned()), Some(c.page.clone()))
    } else if !c.run.is_empty() {
        (Some("run".to_owned()), Some(c.run.clone()))
    } else if !c.insert.is_empty() {
        (Some("insert".to_owned()), Some(c.insert.clone()))
    } else {
        (None, None)
    };
    ExtensionContributionDto {
        extension: ext_id.to_owned(),
        extension_title: ext_title.to_owned(),
        generation: 0,
        id: c.id.clone(),
        slot: c.slot.clone(),
        label: c.label.clone(),
        icon: if c.icon.is_empty() {
            "puzzle".to_owned()
        } else {
            c.icon.clone()
        },
        title: if c.tooltip.is_empty() {
            c.label.clone()
        } else {
            c.tooltip.clone()
        },
        action_kind,
        target,
        tone: (!c.tone.is_empty()).then(|| c.tone.clone()),
        order: Some(c.order.round() as i32),
    }
}

type LiveLoadReply = Result<LiveLoadOutcome, String>;

pub(super) enum WorkerCommand {
    List {
        notebook: Option<VmNotebook>,
        locale: String,
        enabled_map: EnabledMap,
        dark: bool,
        reply: mpsc::Sender<Result<(ExtVmListDto, Option<ExtensionAppOverlayDto>), String>>,
    },
    RenderView {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        extension_id: String,
        view_id: Option<String>,
        params: Option<JsonValue>,
        reply: mpsc::Sender<Result<ExtViewResultDto, String>>,
    },
    DispatchAction {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        extension_id: String,
        view_id: Option<String>,
        action_id: String,
        payload: Option<JsonValue>,
        form_state: Option<JsonValue>,
        reply: mpsc::Sender<Result<CallStep, String>>,
    },
    RunCommand {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        extension_id: String,
        command_id: String,
        args: Option<JsonValue>,
        /// The name of the page on screen (`ctx.page`).
        page: Option<String>,
        reply: mpsc::Sender<Result<CallStep, String>>,
    },
    EvalConsole {
        notebook: VmNotebook,
        /// `None`: whatever language the session already runs in.
        locale: Option<String>,
        /// `None`: the switches the session already has (the built-ins on and the notebook's
        /// own extensions off when it is new).
        enabled_map: Option<EnabledMap>,
        code: String,
        extension_id: Option<String>,
        allow_write: bool,
        blood_toolchain_path: Option<String>,
        reply: mpsc::Sender<Result<ExtConsoleResultDto, String>>,
    },
    EvalMacro {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        extension_id: String,
        macro_name: String,
        arguments: String,
        page_path: Option<String>,
        reply: mpsc::Sender<Result<ExtMacroEvalResultDto, String>>,
    },
    AnswerQuestion {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        call_id: i64,
        is_wasm: bool,
        cancelled: bool,
        answer: Option<JsonValue>,
        reply: mpsc::Sender<Result<CallStep, String>>,
    },
    /// The model's answer to the `brulion.ai` call `ticket`.
    AnswerModel {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        ticket: u64,
        answer: VariantMap,
        /// [`ReactionFeed::switches`] before the app was asked.
        switches: u64,
        /// `None`: the call is gone.
        reply: mpsc::Sender<Result<Option<CallStep>, String>>,
    },
    /// Nobody waits for the call `ticket` any longer.
    GiveUpModel { ticket: u64 },
    /// Nobody can answer the questions extensions ask any longer.
    CancelQuestions,
    /// Runs the reactions to what the feed has in the session of `notebook`; without one there is nothing
    /// that could react.
    React {
        notebook: VmNotebook,
        switches: Vec<(String, bool)>,
        reply: mpsc::Sender<ReactionRound>,
    },
    LoadLive {
        notebook: VmNotebook,
        locale: Option<String>,
        enabled_map: Option<EnabledMap>,
        dark: bool,
        spec: LiveExtensionSnapshot,
        reply: mpsc::Sender<LiveLoadReply>,
    },
    ApplyPlugin {
        notebook: VmNotebook,
        locale: Option<String>,
        enabled_map: Option<EnabledMap>,
        dark: bool,
        spec: LiveExtensionSnapshot,
        reply: mpsc::Sender<LiveLoadReply>,
    },
    ApproveEphemeral {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        dark: bool,
        id: String,
        expected_sha256: String,
        reply: mpsc::Sender<Result<EphemeralApproveOutcome, String>>,
    },
    RejectEphemeral {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        dark: bool,
        id: String,
        reply: mpsc::Sender<Result<(bool, Option<ExtensionAppOverlayDto>), String>>,
    },
    ExportEphemeral {
        notebook: VmNotebook,
        locale: Option<String>,
        enabled_map: Option<EnabledMap>,
        id: String,
        title: Option<String>,
        out_path: Option<String>,
        raw: bool,
        link: bool,
        reply: mpsc::Sender<Result<(EphemeralExportResultDto, Vec<String>), String>>,
    },
    ResetBloodScratch {
        notebook: Option<VmNotebook>,
        reply: mpsc::Sender<Result<bool, String>>,
    },
    UnloadLive {
        notebook: VmNotebook,
        locale: Option<String>,
        enabled_map: Option<EnabledMap>,
        dark: bool,
        id: String,
        reply: mpsc::Sender<Result<(LiveUnloadResultDto, ExtensionAppOverlayDto), String>>,
    },
    ReloadAll {
        notebook: VmNotebook,
        locale: Option<String>,
        enabled_map: Option<EnabledMap>,
        dark: bool,
        reply: mpsc::Sender<Result<(LiveReloadResultDto, ExtensionAppOverlayDto), String>>,
    },
    ListTimers {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        reply: mpsc::Sender<Result<ExtTimersEventDto, String>>,
    },
    StopTimer {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        id: String,
        reply: mpsc::Sender<Result<ExtTimersEventDto, String>>,
    },
    InspectRuntime {
        notebook: VmNotebook,
        reply: mpsc::Sender<Result<RuntimeInspectResult, String>>,
    },
    ListPluginDocs {
        notebook: VmNotebook,
        reply: mpsc::Sender<Result<PluginDocsListResult, String>>,
    },
    ReadPluginDoc {
        notebook: VmNotebook,
        id: String,
        topic: Option<String>,
        outline: bool,
        section: Option<String>,
        reply: mpsc::Sender<Result<PluginDocsReadResult, String>>,
    },
    CallPluginTool {
        notebook: VmNotebook,
        locale: Option<String>,
        enabled_map: Option<EnabledMap>,
        plugin_id: String,
        toolset_id: String,
        tool_name: String,
        input: brulion_wasm_plugins::ToolCallInput,
        restricted_mode: bool,
        reply: mpsc::Sender<Result<super::dto::PluginToolCallOutcome, String>>,
    },
    RunSeam {
        notebook: VmNotebook,
        locale: Option<String>,
        enabled_map: Option<EnabledMap>,
        plugin_id: String,
        seam: String,
        key: String,
        params: JsonValue,
        restricted_mode: bool,
        reply: mpsc::Sender<Result<super::dto::PluginSeamCallOutcome, String>>,
    },
    CollectPromptSections {
        notebook: VmNotebook,
        locale: Option<String>,
        enabled_map: Option<EnabledMap>,
        allowed_keys: Option<Vec<String>>,
        input: brulion_wasm_plugins::PromptSectionInput,
        restricted_mode: bool,
        reply: mpsc::Sender<Result<super::dto::PromptSectionsCollectOutcome, String>>,
    },
    RunMiddleware {
        notebook: VmNotebook,
        locale: Option<String>,
        enabled_map: Option<EnabledMap>,
        request: super::dto::MiddlewareRunRequest,
        restricted_mode: bool,
        reply: mpsc::Sender<Result<super::dto::MiddlewareRunOutcome, String>>,
    },
}

/// The session of `notebook`, following the files on disk, the notebook's device state and the
/// switches of this request: a new one only for another notebook, device state folder or
/// language; otherwise the one that is there, where only the extensions whose code or state
/// changed are loaded or unloaded.
pub(super) fn ensure_session<'a>(
    slot: &'a mut Option<VmSession>,
    notebook: &VmNotebook,
    locale: Option<&str>,
    enabled_map: Option<&EnabledMap>,
    shared: &SharedVmState,
) -> Result<&'a mut VmSession, String> {
    let norm_root = normalize_root_str(&notebook.root);
    let norm_locale = match (locale, slot.as_ref()) {
        (Some(wanted), _) => normalize_locale(Some(wanted)),
        (None, Some(existing)) => existing.locale.clone(),
        (None, None) => normalize_locale(None),
    };
    let reusable = slot.as_ref().is_some_and(|s| {
        s.vault_root == norm_root
            && s.device_state == notebook.device_state
            && s.locale == norm_locale
    });
    if reusable {
        if let Some(existing) = slot.as_mut() {
            existing.follow(enabled_map);
            existing.switches_known |= enabled_map.is_some();
        }
    } else {
        // The switches and live overrides outlive a change of language on the same notebook;
        // another notebook starts fresh from its own.
        let same_vault = slot.as_ref().is_some_and(|s| s.vault_root == norm_root);
        let map = enabled_map
            .cloned()
            .or_else(|| {
                slot.as_ref()
                    .filter(|_| same_vault)
                    .map(|s| s.enabled_map.clone())
            })
            .unwrap_or_default();
        let carried_live = if same_vault {
            slot.as_ref()
                .map(|s| s.live_overrides.clone())
                .unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        let carried_pending = if same_vault {
            slot.as_ref()
                .map(|s| s.pending_ephemeral.clone())
                .unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        let switches_known = enabled_map.is_some()
            || (same_vault && slot.as_ref().is_some_and(|s| s.switches_known));
        let earlier = slot.take().and_then(|mut s| {
            s.keep_spent(shared);
            same_vault.then(|| {
                // (The new session begins with the notes as they are now: what changed is found
                // here.)
                s.sync_from_disk();
                s.settle(1);
                s.reactions
            })
        });
        let mut opened = VmSession::open_with_shared(
            &VmNotebook {
                root: norm_root,
                device_state: notebook.device_state.clone(),
            },
            &norm_locale,
            map,
            shared.clone(),
            carried_live,
            carried_pending,
        )?;
        opened.switches_known = switches_known;
        if let Some(reactions) = earlier {
            opened.reactions.carry_on(reactions);
        }
        *slot = Some(opened);
    }
    slot.as_mut()
        .ok_or_else(|| "Luau VM session unavailable".to_owned())
}

pub(super) fn list_without_vault(locale: &str, enabled_map: &EnabledMap) -> ExtVmListDto {
    let lang = normalize_locale(Some(locale));
    let extensions = builtin_extensions()
        .into_iter()
        .map(|b| {
            let id = b.extension.id;
            let enabled = builtin_enabled(enabled_map, &id);
            ExtensionRuntimeDto {
                name: builtin_name(&id, &lang),
                description: builtin_description(&id, &lang),
                builtin: true,
                enabled,
                state: if enabled { "running" } else { "off" }.to_owned(),
                permissions: b.extension.permissions,
                path: None,
                commands: Vec::new(),
                views: Vec::new(),
                errors: Vec::new(),
                hooks: Vec::new(),
                reactions_stopped: None,
                live: None,
                ephemeral: false,
                generation: None,
                abi_version: None,
                source_lang: None,
                id,
            }
        })
        .collect();
    ExtVmListDto {
        available: true,
        vm_version: WasmEngine::version(),
        extensions,
        active_vault_path: None,
        pending_ephemeral: Vec::new(),
    }
}

pub(super) fn vm_worker_loop(rx: mpsc::Receiver<WorkerCommand>, shared: SharedVmState) {
    let mut session: Option<VmSession> = None;

    while let Ok(cmd) = rx.recv() {
        match cmd {
            WorkerCommand::List {
                notebook,
                locale,
                enabled_map,
                dark,
                reply,
            } => {
                let res = match notebook {
                    Some(notebook) => ensure_session(
                        &mut session,
                        &notebook,
                        Some(&locale),
                        Some(&enabled_map),
                        &shared,
                    )
                    .map(|s| (s.list_dto(), Some(s.collect_host_overlay(dark)))),
                    None => {
                        if let Some(closed) = session.take() {
                            closed.keep_spent(&shared);
                        }
                        let mut reg = shared
                            .live_registry
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        *reg = LiveRegistryState::default();
                        Ok((list_without_vault(&locale, &enabled_map), None))
                    }
                };
                // (The window answers the list with whether reactions may run and what it shows.)
                shared.feed.reported(report_of(session.as_ref()));
                let _ = reply.send(res);
            }
            WorkerCommand::RenderView {
                notebook,
                locale,
                enabled_map,
                extension_id,
                view_id,
                params,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| s.render_view(&extension_id, view_id.as_deref(), params.as_ref()));
                let _ = reply.send(res);
            }
            WorkerCommand::DispatchAction {
                notebook,
                locale,
                enabled_map,
                extension_id,
                view_id,
                action_id,
                payload,
                form_state,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| {
                    s.start_action(
                        &extension_id,
                        view_id.as_deref(),
                        &action_id,
                        payload.as_ref(),
                        form_state.as_ref(),
                    )
                });
                let _ = reply.send(res);
            }
            WorkerCommand::RunCommand {
                notebook,
                locale,
                enabled_map,
                extension_id,
                command_id,
                args,
                page,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| {
                    s.start_command(&extension_id, &command_id, args.as_ref(), page.as_deref())
                });
                let _ = reply.send(res);
            }
            WorkerCommand::EvalConsole {
                notebook,
                locale,
                enabled_map,
                code,
                extension_id,
                allow_write,
                blood_toolchain_path,
                reply,
            } => {
                let cache_base = shared
                    .cache_dir
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    locale.as_deref(),
                    enabled_map.as_ref(),
                    &shared,
                )
                .map(|s| {
                    s.eval_console(
                        &code,
                        extension_id.as_deref(),
                        allow_write,
                        blood_toolchain_path.as_deref(),
                        cache_base.as_deref(),
                    )
                });
                let _ = reply.send(res);
            }
            WorkerCommand::EvalMacro {
                notebook,
                locale,
                enabled_map,
                extension_id,
                macro_name,
                arguments,
                page_path,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| {
                    s.eval_macro(&extension_id, &macro_name, &arguments, page_path.as_deref())
                });
                let _ = reply.send(res);
            }
            WorkerCommand::AnswerQuestion {
                notebook,
                locale,
                enabled_map,
                call_id,
                is_wasm,
                cancelled,
                answer,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| s.answer_question(call_id, is_wasm, cancelled, answer.as_ref()));
                let _ = reply.send(res);
            }
            WorkerCommand::AnswerModel {
                notebook,
                locale,
                enabled_map,
                ticket,
                answer,
                switches,
                reply,
            } => {
                // (Following the switches and the files first: an extension switched off or
                // changed meanwhile is unloaded here, and its call with it.)
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| s.answer_model(ticket, answer, switches));
                let _ = reply.send(res);
            }
            WorkerCommand::GiveUpModel { ticket } => {
                if let Some(open) = session.as_mut() {
                    open.give_up_model(ticket);
                }
            }
            WorkerCommand::CancelQuestions => {
                if let Some(open) = session.as_mut() {
                    open.cancel_questions(|_| true);
                }
            }
            WorkerCommand::React {
                notebook,
                switches,
                reply,
            } => {
                let (round, left) = match session.as_mut().filter(|open| open.is_of(&notebook)) {
                    // (Something came in between while this waited: the feed keeps its news.)
                    Some(open) => match shared.feed.take_for(&notebook) {
                        Some(news) => (open.react(switches, news), open.report()),
                        None => (ReactionRound::default(), open.report()),
                    },
                    None => (ReactionRound::default(), VmReport::default()),
                };
                // (Whoever asked decides on the next round by what this one left.)
                shared.feed.reported(left);
                let _ = reply.send(round);
            }
            WorkerCommand::LoadLive {
                notebook,
                locale,
                enabled_map,
                dark,
                spec,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    locale.as_deref(),
                    enabled_map.as_ref(),
                    &shared,
                )
                .map(|s| s.load_live_extension(spec, dark));
                let _ = reply.send(res);
            }
            WorkerCommand::ApplyPlugin {
                notebook,
                locale,
                enabled_map,
                dark,
                spec,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    locale.as_deref(),
                    enabled_map.as_ref(),
                    &shared,
                )
                .map(|s| s.apply_plugin_wasm(spec, dark));
                let _ = reply.send(res);
            }
            WorkerCommand::ApproveEphemeral {
                notebook,
                locale,
                enabled_map,
                dark,
                id,
                expected_sha256,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| s.approve_ephemeral(&id, &expected_sha256, dark));
                let _ = reply.send(res);
            }
            WorkerCommand::RejectEphemeral {
                notebook,
                locale,
                enabled_map,
                dark,
                id,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| s.reject_ephemeral(&id, dark));
                let _ = reply.send(res);
            }
            WorkerCommand::ExportEphemeral {
                notebook,
                locale,
                enabled_map,
                id,
                title,
                out_path,
                raw,
                link,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    locale.as_deref(),
                    enabled_map.as_ref(),
                    &shared,
                )
                .and_then(|s| {
                    s.export_ephemeral_to_vault_note(
                        &id,
                        title.as_deref(),
                        out_path.as_deref(),
                        raw,
                        link,
                    )
                });
                let _ = reply.send(res);
            }
            WorkerCommand::ResetBloodScratch { notebook, reply } => {
                let res = match (&mut session, notebook) {
                    (Some(open), _) => Ok(open.reset_blood_scratch()),
                    (None, Some(nb)) => ensure_session(&mut session, &nb, None, None, &shared)
                        .map(VmSession::reset_blood_scratch),
                    (None, None) => Ok(true),
                };
                let _ = reply.send(res);
            }
            WorkerCommand::UnloadLive {
                notebook,
                locale,
                enabled_map,
                dark,
                id,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    locale.as_deref(),
                    enabled_map.as_ref(),
                    &shared,
                )
                .map(|s| s.unload_live_extension(&id, dark));
                let _ = reply.send(res);
            }
            WorkerCommand::ReloadAll {
                notebook,
                locale,
                enabled_map,
                dark,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    locale.as_deref(),
                    enabled_map.as_ref(),
                    &shared,
                )
                .map(|s| s.reload_all(enabled_map.as_ref(), dark));
                let _ = reply.send(res);
            }
            WorkerCommand::ListTimers {
                notebook,
                locale,
                enabled_map,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| s.list_timers_dto());
                let _ = reply.send(res);
            }
            WorkerCommand::StopTimer {
                notebook,
                locale,
                enabled_map,
                id,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| s.stop_timer_by_id(&id));
                let _ = reply.send(res);
            }
            WorkerCommand::InspectRuntime { notebook, reply } => {
                let res = ensure_session(&mut session, &notebook, None, None, &shared)
                    .map(|s| s.inspect_runtime_dto());
                let _ = reply.send(res);
            }
            WorkerCommand::ListPluginDocs { notebook, reply } => {
                let res = ensure_session(&mut session, &notebook, None, None, &shared)
                    .map(|s| s.list_plugin_docs_dto());
                let _ = reply.send(res);
            }
            WorkerCommand::ReadPluginDoc {
                notebook,
                id,
                topic,
                outline,
                section,
                reply,
            } => {
                let res =
                    ensure_session(&mut session, &notebook, None, None, &shared).and_then(|s| {
                        s.read_plugin_doc_dto(&id, topic.as_deref(), outline, section.as_deref())
                    });
                let _ = reply.send(res);
            }
            WorkerCommand::CallPluginTool {
                notebook,
                locale,
                enabled_map,
                plugin_id,
                toolset_id,
                tool_name,
                input,
                restricted_mode,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    locale.as_deref(),
                    enabled_map.as_ref(),
                    &shared,
                )
                .map(|s| {
                    s.call_plugin_tool(&plugin_id, &toolset_id, &tool_name, &input, restricted_mode)
                });
                let _ = reply.send(res);
            }
            WorkerCommand::RunSeam {
                notebook,
                locale,
                enabled_map,
                plugin_id,
                seam,
                key,
                params,
                restricted_mode,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    locale.as_deref(),
                    enabled_map.as_ref(),
                    &shared,
                )
                .map(|s| s.run_seam(&plugin_id, &seam, &key, params, restricted_mode));
                let _ = reply.send(res);
            }
            WorkerCommand::CollectPromptSections {
                notebook,
                locale,
                enabled_map,
                allowed_keys,
                input,
                restricted_mode,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    locale.as_deref(),
                    enabled_map.as_ref(),
                    &shared,
                )
                .map(|s| {
                    s.collect_prompt_sections(allowed_keys.as_deref(), &input, restricted_mode)
                });
                let _ = reply.send(res);
            }
            WorkerCommand::RunMiddleware {
                notebook,
                locale,
                enabled_map,
                request,
                restricted_mode,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    locale.as_deref(),
                    enabled_map.as_ref(),
                    &shared,
                )
                .map(|s| s.run_middleware(&request, restricted_mode));
                let _ = reply.send(res);
            }
        }
        // (Each change is saved as it is made; this retries one that failed.)
        if let Some(open) = session.as_mut() {
            open.settle(1);
            open.persist_device_state();
        }
        shared.feed.reported(report_of(session.as_ref()));
    }
}

/// The note an extension's code is in, by its id.
pub(super) fn own_page(id: &str) -> Option<&str> {
    id.strip_prefix("page:")
        .or_else(|| id.strip_prefix("wasm:"))
}

pub(super) fn report_of(session: Option<&VmSession>) -> VmReport {
    session.map(VmSession::report).unwrap_or_default()
}

/// Thread-safe handle to the lazily spawned sandboxed Luau VM worker thread.
pub struct ExtensionsVmRuntime {
    pub(super) sender: Mutex<Option<mpsc::Sender<WorkerCommand>>>,
    pub(super) shared: SharedVmState,
}

impl fmt::Debug for ExtensionsVmRuntime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExtensionsVmRuntime")
            .finish_non_exhaustive()
    }
}

impl Default for ExtensionsVmRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl ExtensionsVmRuntime {
    pub fn new() -> Self {
        Self {
            sender: Mutex::new(None),
            shared: SharedVmState::default(),
        }
    }

    /// Attaches the live Tauri `AppHandle` host bridge so `brulion.app.*` operations read real
    /// window state, commands, and device settings and execute UI actions, and captures the
    /// private app cache directory for Blood Scratch builds.
    pub(crate) fn attach_app<R: Runtime>(&self, app: &AppHandle<R>) {
        *self
            .shared
            .host_bridge
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(TauriAppHostBridge(app.clone())));
        if let Ok(cache_dir) = app.path().app_cache_dir() {
            *self
                .shared
                .cache_dir
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(cache_dir);
        }
    }

    /// Whether an extension loaded for this run (`app load`) runs under `id`.
    pub(crate) fn is_live(&self, id: &str) -> bool {
        self.shared
            .live_registry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running_ids
            .iter()
            .any(|running| running == id)
    }

    /// What tells the reactions of what happens in the app.
    pub fn feed(&self) -> &Arc<ReactionFeed> {
        &self.shared.feed
    }

    /// Runs the reactions to what the feed has in the session of `notebook`.
    pub(crate) fn react_blocking(
        &self,
        notebook: &VmNotebook,
        switches: Vec<(String, bool)>,
    ) -> Result<ReactionRound, String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::React {
            notebook: notebook.clone(),
            switches,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())
    }

    pub fn inspect_runtime_blocking(
        &self,
        notebook: &VmNotebook,
    ) -> Result<RuntimeInspectResult, String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::InspectRuntime {
            notebook: notebook.clone(),
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    }

    pub fn list_plugin_docs_blocking(
        &self,
        notebook: &VmNotebook,
    ) -> Result<PluginDocsListResult, String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::ListPluginDocs {
            notebook: notebook.clone(),
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    }

    pub fn read_plugin_doc_blocking(
        &self,
        notebook: &VmNotebook,
        id: &str,
        topic: Option<&str>,
        outline: bool,
        section: Option<&str>,
    ) -> Result<PluginDocsReadResult, String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::ReadPluginDoc {
            notebook: notebook.clone(),
            id: id.to_owned(),
            topic: topic.map(str::to_owned),
            outline,
            section: section.map(str::to_owned),
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    }

    /// Invokes a declared plugin agent tool (`kind: "tool"`).
    #[allow(clippy::too_many_arguments)]
    pub fn call_plugin_tool_blocking(
        &self,
        notebook: &VmNotebook,
        locale: Option<&str>,
        enabled_map: Option<EnabledMap>,
        plugin_id: &str,
        toolset_id: &str,
        tool_name: &str,
        input: brulion_wasm_plugins::ToolCallInput,
        restricted_mode: bool,
    ) -> Result<super::dto::PluginToolCallOutcome, String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::CallPluginTool {
            notebook: notebook.clone(),
            locale: locale.map(str::to_owned),
            enabled_map,
            plugin_id: plugin_id.to_owned(),
            toolset_id: toolset_id.to_owned(),
            tool_name: tool_name.to_owned(),
            input,
            restricted_mode,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Extensions VM worker disconnected".to_owned())?
    }

    /// Invokes a declared pure capability seam (`kind: "seam"`).
    #[allow(clippy::too_many_arguments)]
    pub fn run_seam_blocking(
        &self,
        notebook: &VmNotebook,
        locale: Option<&str>,
        enabled_map: Option<EnabledMap>,
        plugin_id: &str,
        seam: &str,
        key: &str,
        params: JsonValue,
        restricted_mode: bool,
    ) -> Result<super::dto::PluginSeamCallOutcome, String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::RunSeam {
            notebook: notebook.clone(),
            locale: locale.map(str::to_owned),
            enabled_map,
            plugin_id: plugin_id.to_owned(),
            seam: seam.to_owned(),
            key: key.to_owned(),
            params,
            restricted_mode,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Extensions VM worker disconnected".to_owned())?
    }

    /// Collects and caps untrusted-fenced `prompt-sections` from eligible loaded plugins.
    pub fn collect_prompt_sections_blocking(
        &self,
        notebook: &VmNotebook,
        locale: Option<&str>,
        enabled_map: Option<EnabledMap>,
        allowed_keys: Option<Vec<String>>,
        input: brulion_wasm_plugins::PromptSectionInput,
        restricted_mode: bool,
    ) -> Result<super::dto::PromptSectionsCollectOutcome, String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::CollectPromptSections {
            notebook: notebook.clone(),
            locale: locale.map(str::to_owned),
            enabled_map,
            allowed_keys,
            input,
            restricted_mode,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Extensions VM worker disconnected".to_owned())?
    }

    /// Runs a bounded waterfall middleware stage across loaded plugins.
    pub fn run_middleware_blocking(
        &self,
        notebook: &VmNotebook,
        locale: Option<&str>,
        enabled_map: Option<EnabledMap>,
        request: super::dto::MiddlewareRunRequest,
        restricted_mode: bool,
    ) -> Result<super::dto::MiddlewareRunOutcome, String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::RunMiddleware {
            notebook: notebook.clone(),
            locale: locale.map(str::to_owned),
            enabled_map,
            request,
            restricted_mode,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Extensions VM worker disconnected".to_owned())?
    }

    pub(crate) fn set_ai_model(&self, model: VariantMap) {
        *self
            .shared
            .ai_model
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = model;
    }

    /// The page that shows the questions of extensions was loaded again: those it showed are
    /// gone from the screen, and with them whoever could answer.
    pub fn questions_lost(&self) {
        // (Without a worker nothing asks.)
        if let Some(worker) = &*self.sender.lock().unwrap_or_else(|e| e.into_inner())
            && worker.send(WorkerCommand::CancelQuestions).is_err()
        {
            log::warn!("extensions: the VM's thread has ended");
        }
    }

    pub(super) fn send(&self, cmd: WorkerCommand) -> Result<(), String> {
        let mut guard = self.sender.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = guard.as_ref() {
            match tx.send(cmd) {
                Ok(()) => return Ok(()),
                Err(mpsc::SendError(returned)) => {
                    *guard = None;
                    let tx = spawn_vm_worker(self.shared.clone())?;
                    tx.send(returned)
                        .map_err(|_| "Luau VM worker failed to accept request".to_owned())?;
                    *guard = Some(tx);
                    return Ok(());
                }
            }
        }
        let tx = spawn_vm_worker(self.shared.clone())?;
        tx.send(cmd)
            .map_err(|_| "Luau VM worker failed to accept request".to_owned())?;
        *guard = Some(tx);
        Ok(())
    }
}

pub(super) fn spawn_vm_worker(
    shared: SharedVmState,
) -> Result<mpsc::Sender<WorkerCommand>, String> {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("brulion-luau-vm".to_owned())
        .spawn(move || vm_worker_loop(rx, shared))
        .map_err(|e| format!("Cannot spawn Luau VM worker thread: {e}"))?;
    Ok(tx)
}

// ---------------------------------------------------------------------------
// Offline Gym Log Exercise Catalog (`brulion-app-shell`'s `gym.exercises`)
// ---------------------------------------------------------------------------

/// The bundled Gym Log exercise catalog searched by `brulion-app-shell` (`gym.exercises`, the same
/// search the browser WASM build runs); an absent locale is Polish.
pub fn search_exercises(
    query: Option<&str>,
    muscle_group: Option<&str>,
    locale: Option<&str>,
    limit: Option<usize>,
) -> GymExercisesResult {
    let params = GymExercisesParams {
        query: query.map(str::to_owned),
        muscle_group: muscle_group.map(str::to_owned),
        locale: locale.map(str::to_owned),
        limit,
        ..GymExercisesParams::default()
    };
    search_gym_exercises(&params, UiLanguage::Pl)
}
