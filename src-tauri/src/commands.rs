//! Tauri IPC command entrypoints backed by [`crate::backend::AppBackend`].
//!
//! Kept in a submodule rather than crate root so `#[tauri::command]`'s crate-root
//! `#[macro_export]` helpers (`__cmd__rpc`, `__tauri_command_name_rpc`) do not collide with
//! the module-local `pub use` re-exports (`E0255`).

#![forbid(unsafe_code)]

use std::fmt;
use std::sync::Mutex;

use brulion_app_host::{HostEvent, HostEventSink};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::backend::{AppBackend, WatcherTransition};
use crate::notebook_windows::{NotebookWindows, let_note_windows_save, may_leave_notebook};
use crate::reminders::ReminderRuntime;
use crate::rpc::{RpcError, SHELL_EVENT, ShellEvent};
use crate::{shell, watch};

/// Tauri v2 adapter implementing [`HostEventSink`] over a [`tauri::AppHandle`].
///
/// Lets Tauri-independent services in `brulion-app-host` deliver [`HostEvent`]s to the active
/// Tauri webview without depending on `tauri` types directly.
pub struct TauriEventSink<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> TauriEventSink<R> {
    pub fn new(app: AppHandle<R>) -> Self {
        Self { app }
    }
}

impl<R: Runtime> fmt::Debug for TauriEventSink<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TauriEventSink").finish_non_exhaustive()
    }
}

impl<R: Runtime> HostEventSink for TauriEventSink<R> {
    fn emit(&self, event: HostEvent) {
        match event {
            HostEvent::Shell { event } => {
                if let Err(e) = self.app.emit(SHELL_EVENT, *event) {
                    log::warn!("cannot emit {SHELL_EVENT}: {e}");
                }
            }
            HostEvent::Named { channel, payload } => {
                if channel == SHELL_EVENT {
                    if let Err(e) = self.app.emit(SHELL_EVENT, payload) {
                        log::warn!("cannot emit {SHELL_EVENT}: {e}");
                    }
                } else {
                    log::warn!(
                        "TauriEventSink ignoring unmapped named channel `{channel}`; add a static Tauri event constant mapping when migrating that service into brulion-app-host"
                    );
                }
            }
        }
    }
}

/// Typed JSON-RPC entrypoint backed by [`AppBackend`] (`brulion-app-shell`).
///
/// Runs off the async executor via `spawn_blocking`, applies native host side-effects (updating
/// the asset-protocol scope and recursive vault watcher on `vault.open`/`vault.create`/`vault.close`),
/// and emits every drained [`crate::rpc::ShellEvent`] on [`SHELL_EVENT`] (`"brulion:event"`).
///
/// A call about a notebook that is not the open one (any more) is refused with `other_vault`, and
/// before the open one is left its notes' windows save ([`crate::notebook_windows`]).
#[tauri::command]
pub async fn rpc<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    method: String,
    params: Option<serde_json::Value>,
) -> Result<serde_json::Value, RpcError> {
    let gate_started = std::time::Instant::now();
    crate::startup::wait_ready(&app)
        .await
        .map_err(RpcError::internal)?;
    let gate_wait = gate_started.elapsed();
    let is_bootstrap = method == "app.bootstrap";
    let call = app.state::<NotebookWindows>().call_from(window.label());

    let app_for_work = app.clone();
    let params = params.unwrap_or(serde_json::Value::Null);

    // Hunspell's search for corrections runs without holding the backend (it has no events and
    // no host effects): see `spell_suggest_without_holding`.
    if method == "spell.suggest" {
        return tauri::async_runtime::spawn_blocking(move || {
            let state = app_for_work
                .try_state::<Mutex<AppBackend>>()
                .ok_or_else(|| RpcError::internal("Backend state is not initialized"))?;
            {
                let backend = state.lock().unwrap_or_else(|e| e.into_inner());
                app_for_work.state::<NotebookWindows>().check(
                    &call,
                    &method,
                    backend.active_vault_path(),
                )?;
            }
            crate::backend::spell_suggest_without_holding(&state, params)
        })
        .await
        .map_err(|e| RpcError::internal(format!("RPC worker task failed: {e}")))?;
    }

    if may_leave_notebook(&method) {
        let_note_windows_save(&app).await;
    }

    // Release any OS directory watch before permanently deleting a notebook folder (especially
    // important on Windows where an open watch handle can block `remove_dir_all`).
    let pre_stopped_root = if method == "vault.delete"
        && params
            .get("deleteFiles")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
    {
        let active = {
            let state = app
                .try_state::<Mutex<AppBackend>>()
                .ok_or_else(|| RpcError::internal("Backend state is not initialized"))?;
            let backend = state.lock().unwrap_or_else(|e| e.into_inner());
            backend.active_vault_path().map(str::to_owned)
        };
        if let Some(ref root) = active {
            let _ = watch::stop_for_root(&app, root);
        }
        active
    } else {
        None
    };

    let method_for_reminders = method.clone();
    let params_for_automation = params.clone();
    let (outcome, opened) = tauri::async_runtime::spawn_blocking(move || {
        let Some(state) = app_for_work.try_state::<Mutex<AppBackend>>() else {
            let outcome = crate::backend::DispatchOutcome {
                result: Err(RpcError::internal("Backend state is not initialized")),
                events: Vec::new(),
                watcher: WatcherTransition::default(),
            };
            return (outcome, None);
        };
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        app_for_work
            .state::<NotebookWindows>()
            .dispatch(&mut backend, &call, &method, params)
    })
    .await
    .map_err(|e| RpcError::internal(format!("RPC worker task failed: {e}")))?;
    if is_bootstrap {
        crate::startup::log_first_bootstrap(gate_wait, gate_started.elapsed() - gate_wait);
    }

    let mut watcher = outcome.watcher;
    if outcome.result.is_err()
        && watcher.start.is_none()
        && let Some(prev_root) = pre_stopped_root
    {
        watcher.start = Some(prev_root);
    }
    apply_host_effects(&app, watcher).await;

    if let Some(opened) = opened {
        app.state::<NotebookWindows>().tell(opened);
    }
    let event_sink = TauriEventSink::new(app.clone());
    let mut vault_changed = false;
    for ev in outcome.events {
        if matches!(ev, ShellEvent::VaultChanged { .. }) {
            vault_changed = true;
        }
        event_sink.emit_shell(ev);
    }
    if outcome.result.is_ok()
        && let Some(rt) = app.try_state::<ReminderRuntime>()
    {
        if matches!(
            method_for_reminders.as_str(),
            "vault.open"
                | "vault.create"
                | "vault.close"
                | "vault.delete"
                | "vault.openDocs"
                | "settings.set"
                | "theme.setAppearance"
        ) {
            rt.notify_settings_or_vault_changed(vault_changed);
        } else if vault_changed {
            rt.notify_index_changed();
        }
    }

    // Stop any live ACP session or streaming built-in AI turn linked to a deleted thread so
    // background agents do not keep running as orphans after deletion.
    if outcome.result.is_ok() && method_for_reminders == "agents.delete" {
        if let Some(tid) = params_for_automation
            .get("threadId")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
        {
            if let Some(ai_rt) = app.try_state::<crate::ai::AiStreamRuntime>() {
                ai_rt.cancel_by_thread(&tid);
            }
            let app_stop = app.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                crate::remote_threads::stop_acp_sessions_for_deleted_thread(&app_stop, &tid);
                crate::acp_agents::bump_chat_live_revision();
            })
            .await;
        } else {
            crate::acp_agents::bump_chat_live_revision();
        }
    }

    // Dispatch reactive vault automation rules asynchronously without blocking the RPC response.
    if let Ok(ref res_val) = outcome.result {
        for ev in
            extract_vault_automation_events(&method_for_reminders, &params_for_automation, res_val)
        {
            let app_ev = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = crate::automation::dispatch_vault_event_for_app(app_ev, ev).await;
            });
        }
    }
    outcome.result
}

fn page_title_fallback_from_path(page_path: &str) -> String {
    let base = page_path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(page_path)
        .trim();
    base.strip_suffix(".md")
        .or_else(|| base.strip_suffix(".MD"))
        .unwrap_or(base)
        .to_owned()
}

fn extract_first_tag(res_val: &serde_json::Value, text: &str) -> String {
    if let Some(tags) = res_val.get("tags").and_then(serde_json::Value::as_array) {
        for tag in tags {
            if let Some(raw) = tag.as_str() {
                let cleaned = raw.trim().trim_start_matches('#');
                if !cleaned.is_empty() {
                    return cleaned.to_owned();
                }
            }
        }
    }
    text.split_whitespace()
        .find_map(|w| {
            if !w.starts_with('#') || w.starts_with("##") || w.len() <= 1 {
                return None;
            }
            let candidate = w.trim_start_matches('#').trim_end_matches(|c: char| {
                !c.is_alphanumeric() && c != '_' && c != '-' && c != '/'
            });
            if candidate
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
            {
                Some(candidate.to_owned())
            } else {
                None
            }
        })
        .unwrap_or_default()
}

/// Maps a successful JSON-RPC response into zero or more reactive vault automation events.
pub(crate) fn extract_vault_automation_events(
    method: &str,
    params: &serde_json::Value,
    res_val: &serde_json::Value,
) -> Vec<crate::automation::VaultEventInput> {
    let mut events = Vec::new();
    match method {
        "page.create" | "page.createUnique" => {
            let page_path = res_val
                .get("id")
                .or_else(|| res_val.get("path"))
                .or_else(|| res_val.pointer("/page/path"))
                .or_else(|| res_val.pointer("/page/id"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let page_title = res_val
                .get("title")
                .or_else(|| res_val.pointer("/page/title"))
                .or_else(|| params.get("title"))
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| page_title_fallback_from_path(&page_path));
            let text = res_val
                .get("content")
                .or_else(|| params.get("content"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            events.push(crate::automation::VaultEventInput {
                trigger: crate::paths::VaultRuleTriggerKind::NoteCreated,
                page_path,
                page_title,
                tag: String::new(),
                text,
            });
        }
        // A clicked link to a page that did not exist made it (empty, or a journal day).
        "page.followLink"
            if res_val.get("created").and_then(serde_json::Value::as_bool) == Some(true) =>
        {
            let page_path = res_val
                .get("pageId")
                .or_else(|| res_val.get("id"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let page_title = res_val
                .get("title")
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| page_title_fallback_from_path(&page_path));
            events.push(crate::automation::VaultEventInput {
                trigger: crate::paths::VaultRuleTriggerKind::NoteCreated,
                page_path,
                page_title,
                tag: String::new(),
                text: String::new(),
            });
        }
        "page.write" | "page.save" | "editor.command" => {
            let text = res_val
                .get("content")
                .or_else(|| res_val.get("source"))
                .or_else(|| params.get("content"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let page_path = res_val
                .get("id")
                .or_else(|| res_val.get("pageId"))
                .or_else(|| res_val.get("path"))
                .or_else(|| res_val.pointer("/page/path"))
                .or_else(|| res_val.pointer("/page/id"))
                .or_else(|| params.get("pageId"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let page_title = res_val
                .get("title")
                .or_else(|| res_val.pointer("/page/title"))
                .or_else(|| params.get("title"))
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| page_title_fallback_from_path(&page_path));
            let first_tag = extract_first_tag(res_val, text);
            if !first_tag.is_empty() {
                events.push(crate::automation::VaultEventInput {
                    trigger: crate::paths::VaultRuleTriggerKind::TagAdded,
                    page_path: page_path.clone(),
                    page_title: page_title.clone(),
                    tag: first_tag.clone(),
                    text: text.to_owned(),
                });
            }
            events.push(crate::automation::VaultEventInput {
                trigger: crate::paths::VaultRuleTriggerKind::NoteEdited,
                page_path,
                page_title,
                tag: first_tag,
                text: text.to_owned(),
            });
        }
        "tasks.toggle"
            if params.get("done").and_then(serde_json::Value::as_bool) == Some(true)
                || res_val
                    .pointer("/task/done")
                    .and_then(serde_json::Value::as_bool)
                    == Some(true) =>
        {
            events.push(crate::automation::VaultEventInput {
                trigger: crate::paths::VaultRuleTriggerKind::TaskCompleted,
                page_path: res_val
                    .pointer("/task/pageId")
                    .or_else(|| res_val.pointer("/task/pagePath"))
                    .or_else(|| res_val.get("pageId"))
                    .or_else(|| params.get("pageId"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                page_title: res_val
                    .pointer("/task/pageTitle")
                    .or_else(|| res_val.get("pageTitle"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                tag: String::new(),
                text: res_val
                    .pointer("/task/text")
                    .or_else(|| res_val.get("text"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            });
        }
        _ => {}
    }
    // An encrypted note's content here is decrypted plaintext: it must never reach a rule's
    // `{{text}}` (plain notes, AI providers), and its file is ciphertext no rule may rewrite.
    events.retain(|e| !brulion_markdown::is_encrypted_note_path(e.page_path.trim()));
    events
}

pub(crate) async fn apply_host_effects<R: Runtime>(app: &AppHandle<R>, watcher: WatcherTransition) {
    if let Some(old_root) = watcher.stop
        && let Err(e) = watch::stop_for_root(app, &old_root)
    {
        log::warn!("cannot stop watcher for {old_root}: {e}");
    }
    if let Some(new_root) = watcher.start {
        if let Err(e) = shell::allow_vault_assets_sync(app, &new_root) {
            log::warn!("cannot allow vault assets for {new_root}: {e}");
        }
        if let Err(e) = watch::start_for_root(app.clone(), new_root.clone()).await {
            log::warn!("cannot start watcher for {new_root}: {e}");
        }
    }
}

/// Reveals a backup `.zip` file (or the backups folder itself) in the host OS file manager.
#[tauri::command]
pub async fn backup_reveal_file<R: Runtime>(
    app: AppHandle<R>,
    backup_name: Option<String>,
) -> Result<bool, String> {
    use tauri_plugin_opener::OpenerExt;

    crate::startup::wait_ready(&app).await?;

    let folder: String = {
        let state = app
            .try_state::<Mutex<AppBackend>>()
            .ok_or_else(|| "Backend state is not initialized".to_owned())?;
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let val = backend
            .dispatch("backups.list", serde_json::json!({}))
            .map_err(|e| e.message)?;
        val.get("folder")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    if folder.is_empty() {
        return Err("No backup folder configured".to_string());
    }
    let target = match backup_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(name) => {
            if name.contains('/') || name.contains('\\') || name.contains("..") {
                return Err("Invalid backup filename".to_string());
            }
            std::path::PathBuf::from(&folder).join(name)
        }
        None => std::path::PathBuf::from(&folder),
    };
    let target_str = target.to_string_lossy().into_owned();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if target.is_file() {
        app.opener()
            .reveal_item_in_dir(&target)
            .map_err(|e| format!("Could not reveal backup file: {e}"))?;
    } else {
        app.opener()
            .open_path(&target_str, None::<&str>)
            .map_err(|e| format!("Could not open backup folder: {e}"))?;
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    app.opener()
        .open_path(&target_str, None::<&str>)
        .map_err(|e| format!("Could not open backup file: {e}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::paths::VaultRuleTriggerKind;

    #[test]
    fn extract_vault_automation_events_handles_flat_page_detail_and_editor_and_tasks() {
        // page.create returns flat PageDetail (`id`, `title`, `content`)
        let created = extract_vault_automation_events(
            "page.create",
            &json!({ "title": "Plan" }),
            &json!({
                "id": "Projects/Plan.md",
                "title": "Plan",
                "content": "# Plan\n- First item\n"
            }),
        );
        assert_eq!(created.len(), 1);
        assert_eq!(created[0].trigger, VaultRuleTriggerKind::NoteCreated);
        assert_eq!(created[0].page_path, "Projects/Plan.md");
        assert_eq!(created[0].page_title, "Plan");
        assert!(created[0].text.contains("First item"));

        // page.createUnique also produces NoteCreated with flat fields
        let unique = extract_vault_automation_events(
            "page.createUnique",
            &json!({ "title": "Zettelkasten" }),
            &json!({
                "id": "202612121200 Zettelkasten.md",
                "title": "Zettelkasten",
                "content": ""
            }),
        );
        assert_eq!(unique.len(), 1);
        assert_eq!(unique[0].trigger, VaultRuleTriggerKind::NoteCreated);
        assert_eq!(unique[0].page_path, "202612121200 Zettelkasten.md");

        // page.write fires both TagAdded and NoteEdited using flat PageDetail fields
        let written = extract_vault_automation_events(
            "page.write",
            &json!({ "pageId": "Notes/Idea.md", "content": "## Heading\nBody #rust/async\n" }),
            &json!({
                "id": "Notes/Idea.md",
                "title": "Idea",
                "content": "## Heading\nBody #rust/async\n",
                "tags": ["rust/async"]
            }),
        );
        assert_eq!(written.len(), 2);
        assert_eq!(written[0].trigger, VaultRuleTriggerKind::TagAdded);
        assert_eq!(written[0].tag, "rust/async");
        assert_eq!(written[0].page_path, "Notes/Idea.md");
        assert_eq!(written[0].page_title, "Idea");
        assert_eq!(written[1].trigger, VaultRuleTriggerKind::NoteEdited);
        assert_eq!(written[1].page_path, "Notes/Idea.md");

        // editor.command returns EditorStateResult (`pageId`, `source`)
        let edited = extract_vault_automation_events(
            "editor.command",
            &json!({ "pageId": "Journal/2026-12-12.md", "command": { "type": "appendBlock" } }),
            &json!({
                "pageId": "Journal/2026-12-12.md",
                "source": "## Daily\n- Met team #work\n"
            }),
        );
        assert_eq!(edited.len(), 2);
        assert_eq!(edited[0].trigger, VaultRuleTriggerKind::TagAdded);
        assert_eq!(edited[0].tag, "work");
        assert_eq!(edited[0].page_path, "Journal/2026-12-12.md");
        assert_eq!(edited[0].page_title, "2026-12-12");
        assert_eq!(edited[1].trigger, VaultRuleTriggerKind::NoteEdited);
        assert_eq!(edited[1].page_path, "Journal/2026-12-12.md");

        // tasks.toggle reads `/task/pageId` when marking a task done
        let toggled = extract_vault_automation_events(
            "tasks.toggle",
            &json!({ "taskId": "Projects/Plan.md:2", "done": true }),
            &json!({
                "task": {
                    "id": "Projects/Plan.md:2",
                    "done": true,
                    "pageId": "Projects/Plan.md",
                    "pageTitle": "Plan",
                    "text": "Ship release"
                }
            }),
        );
        assert_eq!(toggled.len(), 1);
        assert_eq!(toggled[0].trigger, VaultRuleTriggerKind::TaskCompleted);
        assert_eq!(toggled[0].page_path, "Projects/Plan.md");
        assert_eq!(toggled[0].page_title, "Plan");
        assert_eq!(toggled[0].text, "Ship release");
    }

    #[test]
    fn extract_vault_automation_events_skips_encrypted_notes() {
        let plaintext = "tajne hasło: kot123 #ważne\n";
        for method in ["page.write", "page.save", "editor.command"] {
            let events = extract_vault_automation_events(
                method,
                &json!({ "pageId": "Sejf/Hasła ąćęłńóśźż.mdenc", "content": plaintext }),
                &json!({
                    "id": "Sejf/Hasła ąćęłńóśźż.mdenc",
                    "pageId": "Sejf/Hasła ąćęłńóśźż.mdenc",
                    "title": "Hasła ąćęłńóśźż",
                    "content": plaintext,
                    "source": plaintext,
                    "tags": ["ważne"]
                }),
            );
            assert!(events.is_empty(), "{method}: {events:?}");
        }
        let created = extract_vault_automation_events(
            "page.create",
            &json!({ "title": "Sejf" }),
            &json!({ "id": "Sejf/Nowy.MDENC", "title": "Nowy", "content": plaintext }),
        );
        assert!(created.is_empty(), "{created:?}");
        let toggled = extract_vault_automation_events(
            "tasks.toggle",
            &json!({ "done": true }),
            &json!({ "task": { "pageId": "Sejf/Stary.encrypted", "text": plaintext, "done": true } }),
        );
        assert!(toggled.is_empty(), "{toggled:?}");

        // A plain note next to it still fires.
        let plain = extract_vault_automation_events(
            "page.write",
            &json!({ "pageId": "Notatka żółw.md", "content": "Treść #ważne\n" }),
            &json!({ "id": "Notatka żółw.md", "title": "Notatka żółw", "content": "Treść #ważne\n" }),
        );
        assert_eq!(plain.len(), 2);
    }
}
