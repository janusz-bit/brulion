//! Tauri IPC commands and `AppBackend` coordination helpers for the Extensions VM.

use std::collections::HashMap;
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use brulion_app_shell::{ExtensionAppOverlayDto, ExtensionContributionDto, GymExercisesResult};
use brulion_extensions::VariantMap;
use serde_json::Value as JsonValue;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::ai::effective_model_for;
use crate::backend::AppBackend;
use crate::extension_timers::ExtTimersEventDto;
use crate::extensions_ai::{MODEL_TIME, model_answer};
use crate::local_ai::{ModelKind, models_dir_for, resolve_local_model};
use crate::paths::{AiProviderKind, PersistedAiConfig};
use crate::rpc::{RpcError, SHELL_EVENT};

use super::EnabledMap;
use super::app_bridge::apply_pending_app_actions;
use super::blood_scratch::probe_blood_status;
use super::calls::{CallDone, CallStep, WaitingReaction, call_given_up};
use super::convert::normalize_locale;
use super::dto::{
    BloodToolchainStatusDto, EphemeralApproveResultDto, EphemeralExportResultDto,
    ExtActionResultDto, ExtCommandResultDto, ExtConsoleHistoryDto, ExtConsoleResultDto,
    ExtMacroEvalResultDto, ExtViewResultDto, ExtVmListDto, LiveExtensionInfoDto,
    LiveExtensionSnapshot, LiveLoadOutcome, LiveReloadResultDto, LiveUnloadResultDto,
};
use super::policy::builtin_enabled;
use super::session::VmNotebook;
use super::worker::{ExtensionsVmRuntime, WorkerCommand, search_exercises};

// ---------------------------------------------------------------------------
// Tauri AppBackend coordination helpers
// ---------------------------------------------------------------------------

pub(super) struct BackendContextSnapshot {
    pub(super) notebook: Option<VmNotebook>,
    pub(super) locale: String,
    pub(super) enabled_map: EnabledMap,
    pub(super) dark: bool,
}

/// The switches of every extension `extensions.list` knows, by its id there (a built-in's own,
/// `wasm:<path>`, `page:<path>`): the ids this VM lists its extensions by, too.
pub(super) fn enabled_map_of(backend: &mut AppBackend) -> EnabledMap {
    let mut enabled_map = HashMap::new();
    if let Ok(val) = backend.dispatch("extensions.list", JsonValue::Null)
        && let Some(items) = val.get("extensions").and_then(JsonValue::as_array)
    {
        for item in items {
            if let Some(id) = item.get("id").and_then(JsonValue::as_str)
                && let Some(enabled) = item.get("enabled").and_then(JsonValue::as_bool)
            {
                enabled_map.insert(id.to_owned(), enabled);
            }
        }
    }
    enabled_map
}

/// What a request to the VM needs of the app. Refused with the shell's `locked` while App Lock is
/// engaged: every command of the window that runs code or tells of the notebook comes by here
/// (the remote control refuses a locked app's requests itself).
pub(super) fn read_backend_context<R: Runtime>(
    app: &AppHandle<R>,
    requested_locale: Option<&str>,
) -> Result<BackendContextSnapshot, String> {
    let state = app.state::<Mutex<AppBackend>>();
    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
    if backend.is_locked() {
        return Err(RpcError::locked("Unlock the app before running extensions.").to_string());
    }
    let notebook = VmNotebook::of_backend(&backend);

    let settings_val = backend.dispatch("settings.get", JsonValue::Null).ok();
    let locale = if let Some(loc) = requested_locale.map(str::trim).filter(|s| !s.is_empty()) {
        normalize_locale(Some(loc))
    } else {
        let detected = settings_val.as_ref().and_then(|v| {
            v.get("language")
                .and_then(JsonValue::as_str)
                .map(str::to_owned)
        });
        normalize_locale(detected.as_deref())
    };
    // As the remote control reads it for the same overlay (`app load`): the look on screen, which
    // for the theme "system" is not in the theme's name.
    let dark = backend.settings_snapshot().dark;

    let enabled_map = enabled_map_of(&mut backend);
    let ai_config = backend.ai_config();
    drop(backend);
    let vm = app.state::<ExtensionsVmRuntime>();
    vm.attach_app(app);
    vm.set_ai_model(ai_model_info(app, &ai_config));

    Ok(BackendContextSnapshot {
        notebook,
        locale,
        enabled_map,
        dark,
    })
}

/// What `brulion.aiModel()` tells of the model of Settings → AI — no key, no address; empty
/// (`nil`) without a provider.
pub(crate) fn ai_model_info<R: Runtime>(
    app: &AppHandle<R>,
    config: &PersistedAiConfig,
) -> VariantMap {
    if config.provider == AiProviderKind::None {
        return VariantMap::new();
    }
    let model = effective_model_for(config);
    let local = (config.provider == AiProviderKind::Local)
        .then(|| {
            let dir = models_dir_for(app, ModelKind::Llm).ok()?;
            resolve_local_model(&dir, &model)
        })
        .flatten();
    let settings = brulion_ai::Settings {
        provider: config.provider.as_str().to_owned(),
        model,
        ..brulion_ai::Settings::default()
    };
    let context = i32::try_from(config.local_context_tokens).unwrap_or(i32::MAX);
    brulion_ai::local::model_info(&settings, local.as_ref(), context)
}

pub(super) fn push_host_overlay_to_backend<R: Runtime>(
    app: &AppHandle<R>,
    overlay: Option<ExtensionAppOverlayDto>,
) {
    let events = {
        let state = app.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        // (The window asks for the list after every `extensions.changed`: only news is told.)
        backend.update_host_extension_overlay(overlay)
    };
    for ev in events {
        let _ = app.emit(SHELL_EVENT, ev);
    }
}

/// Has the app follow the notes extensions wrote and tells the windows.
pub(crate) fn show_extension_writes<R: Runtime>(
    app: &AppHandle<R>,
    vault_root: &str,
    mutated_paths: &[String],
) {
    if mutated_paths.is_empty() {
        return;
    }
    let events = {
        let state = app.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.on_extension_writes(vault_root, mutated_paths);
        backend.drain_events()
    };
    for ev in events {
        if let Err(e) = app.emit(SHELL_EVENT, ev) {
            log::warn!("cannot emit {SHELL_EVENT} after an extension's write: {e}");
        }
    }
}

async fn refresh_backend_if_mutated<R: Runtime>(
    app: &AppHandle<R>,
    vault_root: String,
    mutated_paths: &[String],
) {
    if mutated_paths.is_empty() {
        return;
    }
    let (app, paths) = (app.clone(), mutated_paths.to_vec());
    let shown = tauri::async_runtime::spawn_blocking(move || {
        show_extension_writes(&app, &vault_root, &paths);
    })
    .await;
    if let Err(e) = shown {
        log::warn!("failed to refresh AppBackend after Luau extension write: {e}");
    }
}

// ---------------------------------------------------------------------------
// 6 Tauri IPC Commands
// ---------------------------------------------------------------------------

/// Loads or reloads built-in and vault Luau extensions inside the sandboxed VM and returns
/// runtime metadata, registered commands, views, and any load errors.
#[tauri::command]
pub async fn ext_vm_list<R: Runtime>(
    app: AppHandle<R>,
    locale: Option<String>,
) -> Result<ExtVmListDto, String> {
    tauri::async_runtime::spawn_blocking(move || list_blocking(&app, locale.as_deref()))
        .await
        .map_err(|e| format!("ext_vm_list worker failed: {e}"))?
}

/// Every extension as the VM knows it.
pub(crate) fn list_blocking<R: Runtime>(
    app: &AppHandle<R>,
    locale: Option<&str>,
) -> Result<ExtVmListDto, String> {
    let ctx = read_backend_context(app, locale)?;
    let runtime = app.state::<ExtensionsVmRuntime>();
    let (tx, rx) = mpsc::channel();
    runtime.send(WorkerCommand::List {
        notebook: ctx.notebook,
        locale: ctx.locale,
        enabled_map: ctx.enabled_map,
        dark: ctx.dark,
        reply: tx,
    })?;
    let (list, overlay) = rx
        .recv()
        .map_err(|_| "Luau VM worker disconnected".to_owned())??;
    push_host_overlay_to_backend(app, overlay);
    Ok(list)
}

/// Renders an extension's live declarative Luau view (`viewtree`) into a safe `ExtNodeDto` tree.
#[tauri::command]
pub async fn ext_vm_render_view<R: Runtime>(
    app: AppHandle<R>,
    extension_id: String,
    view_id: Option<String>,
    locale: Option<String>,
    theme: Option<String>,
    params: Option<JsonValue>,
) -> Result<ExtViewResultDto, String> {
    let _ = theme;
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, locale.as_deref())?;
        let notebook = ctx
            .notebook
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let runtime = app.state::<ExtensionsVmRuntime>();
        let (tx, rx) = mpsc::channel();
        runtime.send(WorkerCommand::RenderView {
            notebook,
            locale: ctx.locale,
            enabled_map: ctx.enabled_map,
            extension_id,
            view_id,
            params,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    })
    .await
    .map_err(|e| format!("ext_vm_render_view worker failed: {e}"))?
}

/// Dispatches an interactive view action inside the sandboxed Luau VM, flushes any vault file
/// writes, refreshes `AppBackend` and emits `vault.changed`, and returns the freshly re-rendered
/// view plus toast feedback and mutated paths.
#[tauri::command]
pub async fn ext_vm_dispatch_action<R: Runtime>(
    app: AppHandle<R>,
    extension_id: String,
    view_id: Option<String>,
    action_id: String,
    payload: Option<JsonValue>,
    form_state: Option<JsonValue>,
) -> Result<ExtActionResultDto, String> {
    let done = call_extension(&app, MODEL_TIME, move |ctx, notebook, reply| {
        WorkerCommand::DispatchAction {
            notebook,
            locale: ctx.locale,
            enabled_map: ctx.enabled_map,
            extension_id,
            view_id,
            action_id,
            payload,
            form_state,
            reply,
        }
    })
    .await?;
    match done {
        CallDone::Action(result) => Ok(*result),
        CallDone::Command(_) | CallDone::Reaction(_) => {
            Err("ext_vm_dispatch_action got another call's result".to_owned())
        }
    }
}

/// Executes a named Luau extension command in the sandboxed VM and refreshes `AppBackend` when
/// vault notes are mutated.
#[tauri::command]
pub async fn ext_vm_run_command<R: Runtime>(
    app: AppHandle<R>,
    extension_id: String,
    command_id: String,
    args: Option<JsonValue>,
    page: Option<String>,
) -> Result<ExtCommandResultDto, String> {
    run_command_within(&app, MODEL_TIME, extension_id, command_id, args, page).await
}

/// [`ext_vm_run_command`], each answer of the model within `model_time`.
pub(crate) async fn run_command_within<R: Runtime>(
    app: &AppHandle<R>,
    model_time: Duration,
    extension_id: String,
    command_id: String,
    args: Option<JsonValue>,
    page: Option<String>,
) -> Result<ExtCommandResultDto, String> {
    let done = call_extension(app, model_time, move |ctx, notebook, reply| {
        WorkerCommand::RunCommand {
            notebook,
            locale: ctx.locale,
            enabled_map: ctx.enabled_map,
            extension_id,
            command_id,
            args,
            page,
            reply,
        }
    })
    .await?;
    command_result(done)
}

pub(super) fn command_result(done: CallDone) -> Result<ExtCommandResultDto, String> {
    match done {
        CallDone::Command(result) => Ok(*result),
        CallDone::Action(_) | CallDone::Reaction(_) => {
            Err("a command got another call's result".to_owned())
        }
    }
}

/// Starts a call into an extension on the VM's thread and sees it to its end — or to a question
/// for the user —, answering its `brulion.ai` on the way without that thread. The notes it wrote
/// are shown (`vault.changed`) as they come.
async fn call_extension<R, F>(
    app: &AppHandle<R>,
    model_time: Duration,
    command: F,
) -> Result<CallDone, String>
where
    R: Runtime,
    F: FnOnce(
            BackendContextSnapshot,
            VmNotebook,
            mpsc::Sender<Result<CallStep, String>>,
        ) -> WorkerCommand
        + Send
        + 'static,
{
    let app_for_work = app.clone();
    let (notebook, step) = tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app_for_work, None)?;
        let notebook = ctx
            .notebook
            .clone()
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let (tx, rx) = mpsc::channel();
        app_for_work
            .state::<ExtensionsVmRuntime>()
            .send(command(ctx, notebook.clone(), tx))?;
        let step = rx
            .recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())??;
        Ok::<_, String>((notebook, step))
    })
    .await
    .map_err(|e| format!("extension call failed: {e}"))??;
    see_through(app, &notebook, step, model_time).await
}

/// Sees a call of an extension that came as far as `step` to its end — or to a question for the
/// user —, answering its `brulion.ai` on the way.
async fn see_through<R: Runtime>(
    app: &AppHandle<R>,
    notebook: &VmNotebook,
    mut step: CallStep,
    model_time: Duration,
) -> Result<CallDone, String> {
    let mut done = loop {
        let (mut ticket, origin) = match step {
            CallStep::Done(done) => break done,
            CallStep::Model { ticket, origin } => (ticket, origin),
        };
        refresh_backend_if_mutated(app, notebook.root.clone(), &ticket.mutated_paths).await;
        let answered = match model_answer(app, notebook, &mut ticket, model_time).await {
            Some(answer) => {
                let app_for_work = app.clone();
                let (id, notebook) = (ticket.id, notebook.clone());
                tauri::async_runtime::spawn_blocking(move || {
                    answer_model_in_vm(&app_for_work, notebook, id, answer)
                })
                .await
                .map_err(|e| format!("extension call failed: {e}"))??
            }
            None => None,
        };
        match answered {
            Some(next) => step = next,
            None => {
                let _ = app
                    .state::<ExtensionsVmRuntime>()
                    .send(WorkerCommand::GiveUpModel { ticket: ticket.id });
                break call_given_up(&origin, &ticket.extension);
            }
        }
    };
    let mutated = match &done {
        CallDone::Action(result) => &result.mutated_paths,
        CallDone::Command(result) => &result.mutated_paths,
        CallDone::Reaction(done) => &done.mutated_paths,
    };
    refresh_backend_if_mutated(app, notebook.root.clone(), mutated).await;
    let app_actions = match &mut done {
        CallDone::Action(result) if result.ok && result.question.is_none() => {
            std::mem::take(&mut result.app_actions)
        }
        CallDone::Command(result) if result.ok && result.question.is_none() => {
            std::mem::take(&mut result.app_actions)
        }
        _ => Vec::new(),
    };
    if !app_actions.is_empty() {
        let app_for_actions = app.clone();
        let applied = tauri::async_runtime::spawn_blocking(move || {
            apply_pending_app_actions(&app_for_actions, app_actions)
        })
        .await
        .map_err(|e| format!("failed to apply brulion.app actions: {e}"))?;
        if let Err(err) = applied {
            match &mut done {
                CallDone::Action(result) => {
                    result.ok = false;
                    result.error = Some(err);
                }
                CallDone::Command(result) => {
                    result.ok = false;
                    result.error = Some(err);
                }
                CallDone::Reaction(_) => {
                    log::warn!("brulion.app action failed after reaction: {err}");
                }
            }
        }
    }
    Ok(done)
}

/// Asks the model for the reaction `waiting` of `notebook` and sees it to its end: the messages
/// it has for the user.
pub(crate) async fn answer_reaction<R: Runtime>(
    app: &AppHandle<R>,
    notebook: &VmNotebook,
    waiting: WaitingReaction,
) -> Vec<String> {
    match see_through(app, notebook, waiting.0, MODEL_TIME).await {
        Ok(CallDone::Reaction(done)) => done.notices,
        Ok(CallDone::Action(_) | CallDone::Command(_)) => Vec::new(),
        Err(e) => {
            log::error!("an extension's reaction did not come to its end: {e}");
            Vec::new()
        }
    }
}

/// Gives the VM the model's answer to the call `ticket` of `notebook`; `None` when that call is
/// gone: the app is locked, another notebook is open, or the extension was unloaded.
pub(super) fn answer_model_in_vm<R: Runtime>(
    app: &AppHandle<R>,
    notebook: VmNotebook,
    ticket: u64,
    answer: VariantMap,
) -> Result<Option<CallStep>, String> {
    // (Before the app is asked: what is switched after that is seen when the answer is used.)
    let switches = app.state::<ExtensionsVmRuntime>().feed().switches();
    let Ok(ctx) = read_backend_context(app, None) else {
        return Ok(None);
    };
    if ctx.notebook.as_ref() != Some(&notebook) {
        return Ok(None);
    }
    let (tx, rx) = mpsc::channel();
    app.state::<ExtensionsVmRuntime>()
        .send(WorkerCommand::AnswerModel {
            notebook,
            locale: ctx.locale,
            enabled_map: ctx.enabled_map,
            ticket,
            answer,
            switches,
            reply: tx,
        })?;
    rx.recv()
        .map_err(|_| "Luau VM worker disconnected".to_owned())?
}

/// Evaluates a Blood Scratch / REPL snippet synchronously on the VM worker thread (used by `ipc_server`).
impl ExtensionsVmRuntime {
    pub fn eval_console_blocking(
        &self,
        notebook: Option<&VmNotebook>,
        code: &str,
        extension_id: Option<&str>,
        allow_write: bool,
        blood_toolchain_path: Option<&str>,
    ) -> ExtConsoleResultDto {
        let Some(notebook) = notebook else {
            return ExtConsoleResultDto {
                ok: false,
                status: "error".to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs: Vec::new(),
                elapsed_ms: 0,
                mutated_paths: Vec::new(),
                error: Some("No active vault is open.".to_owned()),
                app_actions: Vec::new(),
            };
        };
        let (tx, rx) = mpsc::channel();
        // The remote control names no language and has no switches at hand: the session keeps
        // its own (a new one runs the built-ins only).
        if let Err(e) = self.send(WorkerCommand::EvalConsole {
            notebook: notebook.clone(),
            locale: None,
            enabled_map: None,
            code: code.to_owned(),
            extension_id: extension_id.map(str::to_owned),
            allow_write,
            blood_toolchain_path: blood_toolchain_path.map(str::to_owned),
            reply: tx,
        }) {
            return ExtConsoleResultDto {
                ok: false,
                status: "error".to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs: Vec::new(),
                elapsed_ms: 0,
                mutated_paths: Vec::new(),
                error: Some(e),
                app_actions: Vec::new(),
            };
        }
        match rx.recv() {
            Ok(Ok(res)) => res,
            Ok(Err(e)) => ExtConsoleResultDto {
                ok: false,
                status: "error".to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs: Vec::new(),
                elapsed_ms: 0,
                mutated_paths: Vec::new(),
                error: Some(e),
                app_actions: Vec::new(),
            },
            Err(_) => ExtConsoleResultDto {
                ok: false,
                status: "error".to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs: Vec::new(),
                elapsed_ms: 0,
                mutated_paths: Vec::new(),
                error: Some("Extensions VM worker disconnected".to_owned()),
                app_actions: Vec::new(),
            },
        }
    }

    /// Returns numbered console lines from the bounded ring buffer (`app console`).
    pub fn console_lines(&self, since: Option<u64>, limit: usize) -> ExtConsoleHistoryDto {
        self.shared
            .console_log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .query(since, limit)
    }

    /// Appends a line directly to the bounded console ring buffer.
    pub fn record_console_line(&self, kind: &str, text: &str, source: &str) -> u64 {
        self.shared
            .console_log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(kind, text, source)
    }

    /// Returns all currently active live IPC extensions (`app extensions` -> `live`).
    pub fn list_live_blocking(&self) -> Vec<LiveExtensionInfoDto> {
        self.shared
            .live_registry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extensions
            .values()
            .cloned()
            .collect()
    }

    /// Returns all UI contributions declared by currently active live IPC extensions
    /// (optionally filtered to `slot`).
    pub fn live_contributions(&self, slot: Option<&str>) -> Vec<ExtensionContributionDto> {
        let reg = self
            .shared
            .live_registry
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        reg.contributions
            .iter()
            .filter(|c| slot.is_none_or(|wanted| c.slot == wanted))
            .cloned()
            .collect()
    }

    /// Loads or stages a live WASM plugin in the active VM session (`app load`).
    pub fn load_live_blocking(
        &self,
        notebook: &VmNotebook,
        dark: bool,
        spec: LiveExtensionSnapshot,
    ) -> Result<LiveLoadOutcome, String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::LoadLive {
            notebook: notebook.clone(),
            locale: None,
            enabled_map: None,
            dark,
            spec,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Extensions VM worker disconnected".to_owned())?
    }

    /// Atomically hot-swaps a compiled WASM plugin with rollback on failure (`pluginApply`).
    pub fn apply_plugin_blocking(
        &self,
        notebook: &VmNotebook,
        dark: bool,
        spec: LiveExtensionSnapshot,
    ) -> Result<LiveLoadOutcome, String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::ApplyPlugin {
            notebook: notebook.clone(),
            locale: None,
            enabled_map: None,
            dark,
            spec,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Extensions VM worker disconnected".to_owned())?
    }

    /// Exports an active ephemeral WASM plugin into a durable vault note under `Plugins/`
    /// (`pluginExport` / `ext_vm_export_ephemeral`). Never writes `.brulion/ext-approvals.json`.
    #[allow(clippy::too_many_arguments)]
    pub fn export_ephemeral_blocking(
        &self,
        notebook: &VmNotebook,
        locale: Option<&str>,
        enabled_map: Option<EnabledMap>,
        id: &str,
        title: Option<&str>,
        out_path: Option<&str>,
        raw: bool,
        link: bool,
    ) -> Result<(EphemeralExportResultDto, Vec<String>), String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::ExportEphemeral {
            notebook: notebook.clone(),
            locale: locale.map(str::to_owned),
            enabled_map,
            id: id.to_owned(),
            title: title.map(str::to_owned),
            out_path: out_path.map(str::to_owned),
            raw,
            link,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Extensions VM worker disconnected".to_owned())?
    }

    /// Unloads a live extension (or pending ephemeral approval) and restores any shadowed
    /// page/built-in (`app unload`).
    pub fn unload_live_blocking(
        &self,
        notebook: &VmNotebook,
        dark: bool,
        id: &str,
    ) -> Result<(LiveUnloadResultDto, ExtensionAppOverlayDto), String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::UnloadLive {
            notebook: notebook.clone(),
            locale: None,
            enabled_map: None,
            dark,
            id: id.to_owned(),
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Extensions VM worker disconnected".to_owned())?
    }

    /// Reloads all vault and built-in extensions from disk while keeping live extensions (`app reload`).
    pub fn reload_blocking(
        &self,
        notebook: &VmNotebook,
        dark: bool,
    ) -> Result<(LiveReloadResultDto, ExtensionAppOverlayDto), String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::ReloadAll {
            notebook: notebook.clone(),
            locale: None,
            enabled_map: None,
            dark,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Extensions VM worker disconnected".to_owned())?
    }
}

/// Compiles and evaluates a Blood Scratch / REPL snippet inside a sandboxed `wasmi` instance
/// (read-only by default; `allow_write: true` grants `"write"` only, never `"ai"` or `"app"`).
/// Returns `status: "blood_toolchain_unavailable"` on Android or when `blood` / `wasm-ld` is absent.
#[tauri::command]
pub async fn ext_vm_eval_console<R: Runtime>(
    app: AppHandle<R>,
    code: String,
    extension_id: Option<String>,
    allow_write: Option<bool>,
) -> Result<ExtConsoleResultDto, String> {
    let app_for_work = app.clone();
    let (vault_root, mut result) = tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app_for_work, None)?;
        let notebook = ctx
            .notebook
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let configured_blood =
            crate::platform_desktop::configured_blood_toolchain_path(&app_for_work);
        let runtime = app_for_work.state::<ExtensionsVmRuntime>();
        let (tx, rx) = mpsc::channel();
        runtime.send(WorkerCommand::EvalConsole {
            notebook: notebook.clone(),
            locale: Some(ctx.locale),
            enabled_map: Some(ctx.enabled_map),
            code,
            extension_id,
            allow_write: allow_write.unwrap_or(false),
            blood_toolchain_path: configured_blood,
            reply: tx,
        })?;
        let res = rx
            .recv()
            .map_err(|_| "Extensions VM worker disconnected".to_owned())??;
        Ok::<_, String>((notebook.root, res))
    })
    .await
    .map_err(|e| format!("ext_vm_eval_console worker failed: {e}"))??;

    refresh_backend_if_mutated(&app, vault_root, &result.mutated_paths).await;
    let app_actions = if result.ok {
        std::mem::take(&mut result.app_actions)
    } else {
        Vec::new()
    };
    if !app_actions.is_empty() {
        let app_for_actions = app.clone();
        let applied = tauri::async_runtime::spawn_blocking(move || {
            apply_pending_app_actions(&app_for_actions, app_actions)
        })
        .await
        .map_err(|e| format!("failed to apply brulion.app actions: {e}"))?;
        if let Err(err) = applied {
            result.ok = false;
            result.status = "error".to_owned();
            result.error = Some(err);
        }
    }
    Ok(result)
}

/// Evaluates an extension macro (`{{ext:id/name args}}`) inside the native Luau / WASM VM.
#[tauri::command]
pub async fn ext_vm_eval_macro<R: Runtime>(
    app: AppHandle<R>,
    extension_id: String,
    macro_name: String,
    arguments: Option<String>,
    page_path: Option<String>,
) -> Result<ExtMacroEvalResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app_for_work, None)?;
        let notebook = ctx
            .notebook
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let runtime = app_for_work.state::<ExtensionsVmRuntime>();
        let (tx, rx) = mpsc::channel();
        runtime.send(WorkerCommand::EvalMacro {
            notebook,
            locale: ctx.locale,
            enabled_map: ctx.enabled_map,
            extension_id,
            macro_name,
            arguments: arguments.unwrap_or_default(),
            page_path,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    })
    .await
    .map_err(|e| format!("ext_vm_eval_macro worker failed: {e}"))?
}

/// Resumes or cancels a suspended native Luau / WASM extension question (`brulion.ask`, `choose`, `form`).
#[tauri::command]
pub async fn ext_vm_answer_question<R: Runtime>(
    app: AppHandle<R>,
    call_id: i64,
    is_wasm: Option<bool>,
    cancelled: Option<bool>,
    answer: Option<JsonValue>,
) -> Result<ExtCommandResultDto, String> {
    let done = call_extension(&app, MODEL_TIME, move |ctx, notebook, reply| {
        WorkerCommand::AnswerQuestion {
            notebook,
            locale: ctx.locale,
            enabled_map: ctx.enabled_map,
            call_id,
            is_wasm: is_wasm.unwrap_or(false),
            cancelled: cancelled.unwrap_or(false),
            answer,
            reply,
        }
    })
    .await?;
    command_result(done)
}

/// Takes an extension loaded for this run (`brulion-cli app load`) out again, by the id of its
/// row in `ext_vm_list`: the page or built-in it shadowed runs again. `false` when there is none.
#[tauri::command]
pub async fn ext_vm_unload_live<R: Runtime>(app: AppHandle<R>, id: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, None)?;
        let notebook = ctx
            .notebook
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let (unloaded, overlay) = app
            .state::<ExtensionsVmRuntime>()
            .unload_live_blocking(&notebook, ctx.dark, &id)?;
        push_host_overlay_to_backend(&app, Some(overlay));
        Ok(unloaded.unloaded)
    })
    .await
    .map_err(|e| format!("ext_vm_unload_live worker failed: {e}"))?
}

pub(super) fn search_exercises_if_enabled(
    enabled_map: &EnabledMap,
    query: Option<&str>,
    muscle_group: Option<&str>,
    locale: Option<&str>,
    limit: Option<usize>,
) -> Result<GymExercisesResult, String> {
    if !builtin_enabled(enabled_map, "silownia") {
        return Err("Extension \"silownia\" is switched off on this device.".to_owned());
    }
    Ok(search_exercises(query, muscle_group, locale, limit))
}

/// Lists active persistent extension timers for the open notebook.
#[tauri::command]
pub async fn ext_vm_list_timers<R: Runtime>(
    app: AppHandle<R>,
) -> Result<ExtTimersEventDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, None)?;
        let Some(notebook) = ctx.notebook else {
            return Ok(ExtTimersEventDto::default());
        };
        let (tx, rx) = mpsc::channel();
        app.state::<ExtensionsVmRuntime>()
            .send(WorkerCommand::ListTimers {
                notebook,
                locale: ctx.locale,
                enabled_map: ctx.enabled_map,
                reply: tx,
            })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    })
    .await
    .map_err(|e| format!("ext_vm_list_timers worker failed: {e}"))?
}

/// Stops an active extension timer by its UI id (`ext:<extId>` or `ext:<extId>:<timerId>`).
#[tauri::command]
pub async fn ext_vm_stop_timer<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> Result<ExtTimersEventDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, None)?;
        let notebook = ctx
            .notebook
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let (tx, rx) = mpsc::channel();
        app.state::<ExtensionsVmRuntime>()
            .send(WorkerCommand::StopTimer {
                notebook,
                locale: ctx.locale,
                enabled_map: ctx.enabled_map,
                id,
                reply: tx,
            })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    })
    .await
    .map_err(|e| format!("ext_vm_stop_timer worker failed: {e}"))?
}

/// Searches the offline bundled Gym Log exercise catalog (`exercises.json` + localized PL/EN
/// instructions) when the built-in `silownia` extension is enabled: `brulion-app-shell`'s
/// `gym.exercises` search behind the extension's switch.
#[tauri::command]
pub async fn ext_vm_exercises_search<R: Runtime>(
    app: AppHandle<R>,
    query: Option<String>,
    muscle_group: Option<String>,
    locale: Option<String>,
    limit: Option<usize>,
) -> Result<GymExercisesResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, locale.as_deref())?;
        search_exercises_if_enabled(
            &ctx.enabled_map,
            query.as_deref(),
            muscle_group.as_deref(),
            locale.as_deref(),
            limit,
        )
    })
    .await
    .map_err(|e| format!("ext_vm_exercises_search worker failed: {e}"))?
}

/// Explicitly approves a staged privileged ephemeral WASM plugin for this session only.
///
/// Security invariant: Tauri WebView command ONLY — never exposed on the IPC remote-control
/// socket or any `GrantScope`, refused behind App Lock, verifies `expected_sha256` fail-closed,
/// and never writes `.brulion/ext-approvals.json`.
#[tauri::command]
pub async fn ext_vm_approve_ephemeral<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    expected_sha256: String,
) -> Result<EphemeralApproveResultDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, None)?;
        let notebook = ctx
            .notebook
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let (tx, rx) = mpsc::channel();
        app.state::<ExtensionsVmRuntime>()
            .send(WorkerCommand::ApproveEphemeral {
                notebook,
                locale: ctx.locale,
                enabled_map: ctx.enabled_map,
                dark: ctx.dark,
                id,
                expected_sha256,
                reply: tx,
            })?;
        let outcome = rx
            .recv()
            .map_err(|_| "Extensions VM worker disconnected".to_owned())??;
        if let Some(overlay) = outcome.overlay {
            push_host_overlay_to_backend(&app, Some(overlay));
        }
        if outcome.result.ok {
            #[cfg(any(
                all(unix, not(any(target_os = "android", target_os = "ios"))),
                windows,
                test,
                feature = "e2e"
            ))]
            crate::ipc_server::record_approved_ephemeral_load(
                &app,
                &outcome.result.id,
                &outcome.title,
                &outcome.permissions,
                &outcome.who,
                outcome.previous.as_ref(),
            );
            #[cfg(not(any(
                all(unix, not(any(target_os = "android", target_os = "ios"))),
                windows,
                test,
                feature = "e2e"
            )))]
            let _ = (
                &outcome.title,
                &outcome.permissions,
                &outcome.who,
                &outcome.previous,
            );
        }
        Ok(outcome.result)
    })
    .await
    .map_err(|e| format!("ext_vm_approve_ephemeral worker failed: {e}"))?
}

/// Discards a staged privileged ephemeral WASM plugin without activating it.
///
/// Security invariant: Tauri WebView command ONLY — never exposed on the IPC socket and refused
/// behind App Lock.
#[tauri::command]
pub async fn ext_vm_reject_ephemeral<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, None)?;
        let notebook = ctx
            .notebook
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let (tx, rx) = mpsc::channel();
        app.state::<ExtensionsVmRuntime>()
            .send(WorkerCommand::RejectEphemeral {
                notebook,
                locale: ctx.locale,
                enabled_map: ctx.enabled_map,
                dark: ctx.dark,
                id,
                reply: tx,
            })?;
        let (removed, overlay) = rx
            .recv()
            .map_err(|_| "Extensions VM worker disconnected".to_owned())??;
        if let Some(overlay) = overlay {
            push_host_overlay_to_backend(&app, Some(overlay));
        }
        Ok(removed)
    })
    .await
    .map_err(|e| format!("ext_vm_reject_ephemeral worker failed: {e}"))?
}

/// Exports an active ephemeral session WASM plugin into a durable vault note under `Plugins/`
/// (`Wtyczki/` / `Erweiterungen/` per UI language). Never writes `.brulion/ext-approvals.json`.
#[tauri::command]
pub async fn ext_vm_export_ephemeral<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    out_path: Option<String>,
) -> Result<EphemeralExportResultDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, None)?;
        let notebook = ctx
            .notebook
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let res = app
            .state::<ExtensionsVmRuntime>()
            .export_ephemeral_blocking(
                &notebook,
                Some(&ctx.locale),
                Some(ctx.enabled_map),
                &id,
                None,
                out_path.as_deref(),
                false,
                false,
            );
        match res {
            Ok((dto, mutated)) => {
                show_extension_writes(&app, &notebook.root, &mutated);
                Ok(dto)
            }
            Err(err) => Ok(EphemeralExportResultDto {
                ok: false,
                path: String::new(),
                sha256: String::new(),
                requires_approval: true,
                error: Some(err),
            }),
        }
    })
    .await
    .map_err(|e| format!("ext_vm_export_ephemeral worker failed: {e}"))?
}

/// Probes whether the external Blood compiler (`blood`) and `wasm-ld` linker are available on
/// this platform/device. Honestly reports `blood_toolchain_unavailable` on Android or when absent.
#[tauri::command]
pub async fn ext_vm_blood_status<R: Runtime>(
    app: AppHandle<R>,
) -> Result<BloodToolchainStatusDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let configured = crate::platform_desktop::configured_blood_toolchain_path(&app);
        Ok(probe_blood_status(configured.as_deref()))
    })
    .await
    .map_err(|e| format!("ext_vm_blood_status worker failed: {e}"))?
}

/// Resets Blood Scratch / REPL accumulated definitions and removes its private scratch cache dir.
#[tauri::command]
pub async fn ext_vm_blood_scratch_reset<R: Runtime>(app: AppHandle<R>) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, None)?;
        let (tx, rx) = mpsc::channel();
        app.state::<ExtensionsVmRuntime>()
            .send(WorkerCommand::ResetBloodScratch {
                notebook: ctx.notebook,
                reply: tx,
            })?;
        rx.recv()
            .map_err(|_| "Extensions VM worker disconnected".to_owned())?
    })
    .await
    .map_err(|e| format!("ext_vm_blood_scratch_reset worker failed: {e}"))?
}
