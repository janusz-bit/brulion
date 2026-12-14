//! Brulion — Tauri v2 shell for desktop (Linux, Windows, macOS) and Android.
//!
//! All notebook, index, Markdown, outliner editor, reminder, backup, IO, extension, theme, and
//! shell domain logic runs directly inside the shared pure-Rust `brulion-app-shell` crate via
//! [`backend::AppBackend`] and the typed [`commands::rpc`] command. Native shell capabilities
//! (tray / close-to-tray on desktop, recursive vault watching, persisted recent vaults,
//! asset-protocol scoping, and the `brulion-android` plugin for exact alarms and all-files
//! access) live beside it.
//!
//! The IPC contract is documented in `docs/TAURI.md`.

#![deny(unsafe_code)]

use std::sync::Mutex;

use tauri::Manager;

pub mod acp_agents;
pub mod ai;
pub mod automation;
pub mod backend;
pub mod clipper;
pub mod cloud_import;
pub mod code_mode;
pub mod code_pty;
pub mod code_tools;
pub mod commands;
pub mod diagnostics;
#[cfg(feature = "e2e")]
pub mod e2e_control;
pub mod extensions_vm;
pub mod index_cache;
pub mod integrations;
pub mod io_publish;
pub mod ipc_server;
pub mod keychain;
pub mod legacy_qt;
pub mod local_ai;
#[cfg(target_os = "linux")]
pub mod media_linux;
pub mod media_semantic;
pub mod paths;
pub mod platform_desktop;
pub mod reminders;
pub mod remote_threads;
pub mod rpc;
pub mod scan_pdf;
pub mod secret_clipboard;
pub mod services;
pub mod shell;
pub mod speech;
pub mod startup;
pub mod sync;
pub mod tray;
pub mod watch;
pub mod webview_capture;
pub mod webview_recovery;

use backend::AppBackend;

/// Warnings and errors of Brulion, Tauri and the plugins go to stderr (terminal / journal).
/// Without a logger the `log` facade drops them, e.g. "tray icon unavailable".
struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        if diagnostics::is_detailed_verbosity() {
            metadata.level() <= log::Level::Debug
        } else {
            metadata.level() <= log::Level::Info
        }
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            let msg = format!("{}", record.args());
            diagnostics::record_rust_log(record.level(), record.target(), &msg);
            if record.level() <= log::Level::Warn {
                eprintln!("[brulion {} {}] {msg}", record.level(), record.target());
            }
        }
    }

    fn flush(&self) {}
}

static LOGGER: StderrLogger = StderrLogger;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    startup::mark_process_start();
    // Before the WebView and any thread: the environment a note's audio and video need.
    #[cfg(target_os = "linux")]
    media_linux::prepare_environment();
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Debug);
    }

    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default();

    #[cfg(desktop)]
    {
        use tauri_plugin_window_state::StateFlags;
        builder = builder
            // Must be registered first: a second launch forwards any `brulion://` URLs and
            // brings the running window up (unless started with `--hidden`, e.g. by autostart).
            .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
                let urls: Vec<String> = args
                    .iter()
                    .skip(1)
                    .filter(|a| a.to_ascii_lowercase().starts_with("brulion://"))
                    .cloned()
                    .collect();
                if !urls.is_empty() {
                    platform_desktop::handle_incoming_urls(app, &urls);
                } else if !tray::start_hidden(&args) {
                    tray::reveal_main_window(app);
                }
            }))
            .plugin(tauri_plugin_global_shortcut::Builder::new().build())
            // Visibility is decided at startup (`--hidden`), never restored.
            .plugin(
                tauri_plugin_window_state::Builder::new()
                    .with_state_flags(StateFlags::all().difference(StateFlags::VISIBLE))
                    .build(),
            )
            .on_window_event(tray::on_window_event);
    }

    #[cfg(target_os = "android")]
    {
        // Used from Rust only for `content://` URI handling on Android; no JS permissions.
        builder = builder.plugin(tauri_plugin_fs::init());
    }

    #[cfg(mobile)]
    {
        // The activity pauses (the app goes to the background, where the system may end it at
        // any time): the index cache is written now.
        builder = builder.on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Suspended) {
                index_cache::save_now(window.app_handle());
            }
        });
    }

    let cli_args: Vec<String> = std::env::args().collect();
    let profile_env = brulion_ipc::ProcessEnvironment::from_process();
    let profile_choice = brulion_ipc::apply_profile(&cli_args, &profile_env);
    let ipc_data_dir = brulion_ipc::profile::app_data_dir(
        brulion_ipc::Platform::current(),
        |name| std::env::var(name).ok(),
        &profile_choice.profile,
    );
    let ipc_runtime = ipc_server::IpcRuntime::new(
        &ipc_data_dir,
        ipc_server::has_remote_control_flag(&cli_args),
    );

    builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_http::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_os::init())
        // Local Android plugin (src-tauri/plugins/brulion-android); neutral on desktop.
        .plugin(tauri_plugin_brulion_android::init())
        .manage(startup::StartupGate::new())
        .manage(ipc_runtime.clone())
        .manage(watch::Watchers::default())
        .manage(tray::CloseToTray::default())
        .manage(diagnostics::DiagnosticsRuntime)
        .manage(platform_desktop::DesktopRuntime::default())
        .manage(webview_recovery::WebviewRecovery::default())
        .manage(extensions_vm::ExtensionsVmRuntime::new())
        .manage(cloud_import::CloudImportRuntime::new())
        .manage(code_pty::PtyTerminalRuntime::new())
        .manage(local_ai::LocalLlamaRuntime::default())
        .manage(ai::AiStreamRuntime::default())
        .manage(speech::SpeechDictationRuntime::default())
        // Every IPC command waits for `.setup(...)` (`startup::gated_handler`): the notebook is
        // opened on a background thread while the WebView loads. External Code preview windows
        // (`code-preview-*`) are unconditionally rejected before reaching any command handler.
        .invoke_handler(preview_isolated_handler(startup::gated_handler(
            tauri::generate_handler![
                commands::rpc,
                commands::backup_reveal_file,
                shell::default_vault_dir,
                shell::allow_vault_assets,
                watch::watch_start,
                watch::watch_stop,
                tray::set_close_to_tray,
                tray::quit_app,
                tray::show_main_window,
                sync::sync_get_config,
                sync::sync_save_config,
                sync::sync_test_connection,
                sync::sync_run_now,
                sync::sync_cancel,
                sync::sync_get_pending_deletions,
                sync::sync_resolve_deletion_guard,
                sync::sync_get_history,
                sync::sync_clear_history,
                sync::sync_keychain_status,
                ai::ai_get_config,
                ai::ai_save_config,
                ai::ai_test_connection,
                ai::ai_send_message,
                ai::ai_send_message_stream,
                ai::ai_cancel_stream,
                ai::ai_apply_proposed_change,
                ai::ai_build_report,
                ai::ai_writing_run,
                local_ai::ai_local_models_status,
                local_ai::ai_local_model_download,
                local_ai::ai_local_model_pause,
                local_ai::ai_local_model_delete,
                local_ai::ai_local_model_add_custom,
                local_ai::ai_local_model_set_projector,
                local_ai::ai_local_stop_server,
                io_publish::io_list_capabilities,
                io_publish::io_run_import,
                io_publish::io_analyze_csv_file,
                io_publish::io_run_export,
                io_publish::publish_preview,
                io_publish::publish_to_folder,
                io_publish::publish_list_targets,
                io_publish::publish_save_target,
                io_publish::publish_delete_target,
                io_publish::publish_test_target,
                io_publish::publish_run_target,
                io_publish::publish_unpublish_target,
                cloud_import::cloud_mstodo_start_auth,
                cloud_import::cloud_mstodo_poll_auth,
                cloud_import::cloud_mstodo_cancel_auth,
                cloud_import::cloud_mstodo_import,
                cloud_import::cloud_onenote_list_notebooks,
                cloud_import::cloud_onenote_import,
                cloud_import::cloud_todoist_verify,
                cloud_import::cloud_todoist_import,
                cloud_import::cloud_airtable_list_bases,
                cloud_import::cloud_airtable_list_tables,
                cloud_import::cloud_airtable_import,
                clipper::clipper_get_status,
                clipper::clipper_install_host,
                clipper::clipper_uninstall_host,
                clipper::clipper_save_config,
                clipper::clipper_preview_clip,
                integrations::github_get_config,
                integrations::github_save_config,
                integrations::github_test_connection,
                integrations::github_sync_now,
                integrations::github_local_changes,
                integrations::github_commit_changes,
                integrations::github_clone_as_vault,
                integrations::caldav_get_config,
                integrations::caldav_save_config,
                integrations::caldav_test_connection,
                integrations::caldav_sync_now,
                integrations::caldav_list_events,
                integrations::caldav_create_event,
                integrations::caldav_update_event,
                integrations::caldav_delete_event,
                integrations::caldav_rsvp_event,
                integrations::syncthing_get_config,
                integrations::syncthing_save_config,
                integrations::syncthing_status,
                integrations::syncthing_write_stignore,
                automation::schedule_list,
                automation::schedule_save,
                automation::schedule_delete,
                automation::schedule_run_now,
                automation::schedule_check_due,
                automation::webhook_list,
                automation::webhook_save,
                automation::webhook_delete,
                automation::webhook_set_listener,
                automation::webhook_test_trigger,
                automation::automation_rules_list,
                automation::automation_rules_save,
                automation::automation_rules_delete,
                automation::automation_rules_test_fire,
                automation::automation_rules_dispatch_event,
                automation::automation_uri_status,
                automation::automation_uri_set_policy,
                automation::automation_uri_key_action,
                automation::automation_uri_build,
                automation::automation_uri_preview,
                automation::automation_uri_execute,
                extensions_vm::ext_vm_list,
                extensions_vm::ext_vm_render_view,
                extensions_vm::ext_vm_dispatch_action,
                extensions_vm::ext_vm_run_command,
                extensions_vm::ext_vm_eval_console,
                extensions_vm::ext_vm_eval_macro,
                extensions_vm::ext_vm_answer_question,
                extensions_vm::ext_vm_exercises_search,
                services::mcp_supervisor_status,
                services::mcp_supervisor_configure,
                services::mcp_supervisor_restart,
                services::mcp_supervisor_clear_log,
                services::hook_server_status,
                services::hook_server_configure,
                services::hook_server_restart,
                services::hook_server_rotate_token,
                services::hook_server_clear_log,
                code_mode::code_projects_list,
                code_mode::code_projects_add,
                code_mode::code_projects_remove,
                code_mode::code_git_status,
                code_mode::code_git_diff,
                code_mode::code_git_stage,
                code_mode::code_git_discard,
                code_mode::code_git_commit,
                code_mode::code_git_switch_branch,
                code_mode::code_git_checkpoint,
                code_mode::code_files_list,
                code_mode::code_file_read,
                code_mode::code_terminal_exec,
                acp_agents::acp_discover_agents,
                acp_agents::acp_session_start,
                acp_agents::acp_session_send,
                acp_agents::acp_session_respond_permission,
                acp_agents::acp_session_cancel,
                acp_agents::acp_session_stop,
                acp_agents::acp_session_poll,
                acp_agents::agent_usage_summary,
                acp_agents::agent_limits_status,
                acp_agents::secret_drop_create,
                acp_agents::secret_drop_list_or_discard,
                acp_agents::acp_devices_manage,
                acp_agents::acp_share_status,
                acp_agents::acp_share_start,
                acp_agents::acp_share_stop,
                acp_agents::acp_share_create_pairing_code,
                acp_agents::acp_share_revoke_device,
                acp_agents::acp_share_update_scopes,
                remote_threads::acp_remote_overview,
                remote_threads::acp_remote_thread_read,
                remote_threads::acp_remote_thread_send,
                remote_threads::acp_remote_thread_start,
                remote_threads::acp_remote_thread_stop,
                remote_threads::acp_remote_thread_answer,
                remote_threads::acp_remote_thread_option,
                remote_threads::acp_remote_thread_resume,
                remote_threads::acp_remote_project_branches,
                remote_threads::acp_remote_project_changes,
                media_semantic::pdf_inspect,
                media_semantic::pdf_add_annotation,
                media_semantic::media_inspect,
                media_semantic::media_save_transcript,
                media_semantic::webpicture_download,
                media_semantic::docscan_to_pdf,
                media_semantic::semantic_status,
                media_semantic::semantic_reindex,
                media_semantic::semantic_search,
                media_semantic::semantic_models_status,
                media_semantic::semantic_model_download,
                media_semantic::semantic_model_pause,
                media_semantic::semantic_model_delete,
                speech::speech_models_status,
                speech::speech_model_download,
                speech::speech_model_pause,
                speech::speech_model_delete,
                speech::speech_transcribe_file,
                speech::speech_dictation_start,
                speech::speech_dictation_push_pcm,
                speech::speech_dictation_stop,
                reminders::reminders_status,
                reminders::reminders_preview_sound,
                reminders::reminders_send_test,
                reminders::reminders_dismiss_missed,
                diagnostics::diag_get_logs,
                diagnostics::diag_set_detailed,
                diagnostics::diag_clear_logs,
                diagnostics::diag_export_logs,
                diagnostics::diag_log_event,
                platform_desktop::desktop_get_settings,
                platform_desktop::desktop_save_settings,
                platform_desktop::desktop_take_pending_deep_links,
                platform_desktop::desktop_open_page_window,
                platform_desktop::desktop_open_quick_capture,
                platform_desktop::desktop_open_tray_calendar,
                platform_desktop::desktop_return_to_main,
                platform_desktop::app_check_update,
                platform_desktop::app_dismiss_update,
                ipc_server::ipc_get_status,
                ipc_server::ipc_set_enabled,
                ipc_server::ipc_ui_reply,
                ipc_server::ipc_report_ui_state,
                ipc_server::ipc_take_pending_actions,
                webview_recovery::webview_recovery_take,
                secret_clipboard::clipboard_copy_secret,
                code_pty::code_pty_spawn,
                code_pty::code_pty_input,
                code_pty::code_pty_resize,
                code_pty::code_pty_snapshot,
                code_pty::code_pty_search,
                code_pty::code_pty_close,
                code_pty::code_pty_list,
                code_tools::code_git_remote_op,
                code_tools::code_git_stash,
                code_tools::code_git_diff_base,
                code_tools::code_git_stage_hunk,
                code_tools::code_git_worktrees,
                code_tools::code_git_clone,
                code_tools::code_git_pr,
                code_tools::code_repo_search,
                code_tools::code_file_highlight,
                code_tools::code_threads_list,
                code_tools::code_threads_action,
                code_tools::code_scripts_load,
                code_tools::code_scripts_save,
                code_tools::code_open_in_ide,
                code_tools::code_open_preview_window,
                scan_pdf::docscan_detect_corners,
                scan_pdf::docscan_process_page,
                scan_pdf::docscan_save_pages_pdf,
                scan_pdf::pdf_render_page,
                scan_pdf::pdf_search_text,
                scan_pdf::pdf_add_visual_annotation,
            ],
        )))
        .setup(move |app| {
            let startup_guard = app.state::<startup::StartupGate>().begin_setup();
            let mut timeline = startup::StartupTimeline::new();
            timeline.set_offset(startup::since_process_start());
            tray::show_main_window_at_start(app.handle());
            #[cfg(target_os = "android")]
            if let Ok(data_dir) = app.path().app_data_dir() {
                keychain::set_android_data_dir(data_dir);
            }
            let state_path = app
                .path()
                .app_config_dir()
                .or_else(|_| app.path().app_data_dir())
                .ok()
                .map(|dir| paths::vault_state_path(&dir));
            // `shell-state.json` is read and parsed once; each runtime gets its own section.
            let startup_state = paths::StartupShellState::load(state_path.as_deref());
            let desktop_cfg = startup_state.desktop.clone();
            let log_dir = app
                .path()
                .app_data_dir()
                .or_else(|_| app.path().app_config_dir())
                .ok()
                .map(|dir| dir.join("logs"));
            diagnostics::init_global(log_dir, state_path.clone(), desktop_cfg.detailed_log);
            timeline.mark("config");

            let integrations_state = integrations::IntegrationsState::from_persisted(
                state_path.clone(),
                startup_state.integrations,
            );
            let automation_runtime = automation::AutomationRuntime::from_persisted(
                state_path.clone(),
                startup_state.automation.clone(),
            );
            let services_runtime = services::ServicesRuntime::from_persisted(
                state_path.clone(),
                startup_state.automation,
            );
            let code_mode_runtime = code_mode::CodeModeRuntime::from_persisted(
                state_path.clone(),
                startup_state.code_mode,
            );
            let acp_base_dir = app
                .path()
                .app_data_dir()
                .or_else(|_| app.path().app_config_dir())
                .ok();
            let acp_runtime = acp_agents::AcpAgentsRuntime::with_paths(
                state_path.clone(),
                acp_base_dir.as_ref().map(|dir| dir.join("secret-drops")),
                acp_base_dir.as_ref().map(|dir| dir.join("cache")),
            );
            let default_vault = match shell::default_vault_path_for_startup(app.handle()) {
                Ok(path) => Some(path),
                Err(e) => {
                    log::warn!("cannot resolve default vault path: {e}");
                    None
                }
            };
            let app_data_dir = app.path().app_data_dir().ok();
            let legacy_qt_source =
                legacy_qt::LegacyQtSource::from_process(app_data_dir.as_deref(), &cli_args);
            // On a computer the device state of a notebook lives where `brulion-cli` keeps it;
            // on Android it lives in Tauri's private `app_data_dir` (`<app data>/vaults/<id>`).
            let device_state = backend::device_state_config(&ipc_data_dir, app_data_dir.as_deref());
            let docs_base_dir = app
                .path()
                .app_data_dir()
                .or_else(|_| app.path().app_config_dir())
                .ok();
            let reminders_store_dir = app
                .path()
                .app_data_dir()
                .or_else(|_| app.path().app_config_dir())
                .ok();
            timeline.mark("runtimes");

            // Opening (and indexing) the notebook is most of a cold start. It runs on its own
            // thread so the main thread goes on to show the window and load the WebView at the
            // same time; the rest of the setup follows on the main thread once it is open.
            let handle = app.handle().clone();
            let ipc_runtime = ipc_runtime.clone();
            let vault_state = startup_state.vault;
            let spawned = std::thread::Builder::new()
                .name("brulion-startup".to_owned())
                .spawn(move || {
                    let backend = AppBackend::with_persisted_and_legacy(
                        state_path,
                        vault_state,
                        default_vault,
                        docs_base_dir,
                        Some(legacy_qt_source),
                        device_state,
                    );
                    timeline.mark("backend");
                    if let Some(dir) = backend.device_state_dir() {
                        log::info!("device state: {dir}");
                    }
                    if let Some(summary) = backend.index_load_summary() {
                        startup::emit(&format!("startup: index: {summary}"));
                    }
                    let main_handle = handle.clone();
                    let dispatched = handle.run_on_main_thread(move || {
                        finish_setup(
                            &main_handle,
                            startup_guard,
                            timeline,
                            backend,
                            SetupRuntimes {
                                integrations: integrations_state,
                                automation: automation_runtime,
                                services: services_runtime,
                                code_mode: code_mode_runtime,
                                acp: acp_runtime,
                            },
                            reminders_store_dir,
                            &ipc_runtime,
                            desktop_cfg.remote_control,
                        );
                    });
                    if let Err(e) = dispatched {
                        // The closure (and with it the startup guard) is dropped: every queued
                        // command is told that startup failed instead of waiting for ever.
                        log::error!("cannot finish startup on the main thread: {e}");
                    }
                });
            if let Err(e) = spawned {
                return Err(format!("cannot start the startup thread: {e}").into());
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running Brulion")
        .run(|app, event| {
            // The app ends: the open notebook's index cache is written, and the write waited
            // for, so the next start parses nothing again.
            if matches!(event, tauri::RunEvent::Exit) {
                index_cache::on_exit(app);
            }
        });
}

/// Defense-in-depth invoke guard: rejects every Brulion IPC app command originating from a
/// Code Mode external preview window (`code-preview-*`). Together with `capabilities/*.json`
/// (which never grant `code-preview-*` or `remote` origins any permissions), this guarantees
/// untrusted external preview pages cannot reach Brulion's internal commands even in `tauri dev`.
fn preview_isolated_handler<R, F>(
    handler: F,
) -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static
where
    R: tauri::Runtime,
    F: Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static,
{
    move |invoke| {
        let is_preview = {
            let webview = invoke.message.webview();
            platform_desktop::is_code_preview_window_label(webview.window_ref().label())
                || platform_desktop::is_code_preview_window_label(webview.label())
        };
        if is_preview {
            invoke
                .resolver
                .reject("Brulion IPC is disabled in external Code preview windows.");
            return true;
        }
        handler(invoke)
    }
}

/// The runtimes `.setup(...)` builds before the notebook is open, managed by [`finish_setup`].
struct SetupRuntimes {
    integrations: integrations::IntegrationsState,
    automation: automation::AutomationRuntime,
    services: services::ServicesRuntime,
    code_mode: code_mode::CodeModeRuntime,
    acp: acp_agents::AcpAgentsRuntime,
}

/// The second half of `.setup(...)`, on the main thread once the notebook is open: manages every
/// runtime state in the order the setup always did, opens the startup gate (running the commands
/// that arrived meanwhile) and starts what needs the open notebook.
#[allow(clippy::too_many_arguments)]
fn finish_setup<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    startup_guard: startup::StartupGuard,
    mut timeline: startup::StartupTimeline,
    backend: AppBackend,
    runtimes: SetupRuntimes,
    reminders_store_dir: Option<std::path::PathBuf>,
    ipc_runtime: &ipc_server::IpcRuntime,
    remote_control: bool,
) {
    let SetupRuntimes {
        integrations: integrations_state,
        automation: automation_runtime,
        services: services_runtime,
        code_mode: code_mode_runtime,
        acp: acp_runtime,
    } = runtimes;
    app.state::<tray::CloseToTray>()
        .set_enabled(backend.close_to_tray());
    let initial_vault = backend.active_vault_path().map(str::to_owned);
    app.manage(Mutex::new(backend));
    app.manage(Mutex::new(integrations_state));
    let reminder_runtime = reminders::ReminderRuntime::start(app.clone(), reminders_store_dir);
    app.manage(reminder_runtime);
    timeline.mark("reminders");
    let (webhook_enabled, webhook_port) = automation_runtime.persisted_listener_config();
    if webhook_enabled
        && webhook_port >= 1024
        && let Err(e) = automation_runtime.start_listener_for_app(app.clone(), webhook_port)
    {
        log::warn!("cannot auto-start local webhook listener on 127.0.0.1:{webhook_port}: {e}");
    }
    automation_runtime.set_background_loop_active(true);
    app.manage(automation_runtime);
    let (mcp_auto_start, hooks_auto_start) = services_runtime.persisted_enabled_flags();
    if mcp_auto_start {
        let _ = services_runtime.apply_mcp(app);
    }
    if hooks_auto_start {
        let _ = services_runtime.apply_hook_server(app, None);
    }
    app.manage(services_runtime);
    app.manage(code_mode_runtime);
    app.manage(acp_runtime);
    timeline.mark("services");
    startup_guard.mark_ready();
    timeline.mark("queued-commands");

    if let Some(root) = initial_vault {
        let handle = app.clone();
        if let Err(e) = shell::allow_vault_assets_sync(&handle, &root) {
            log::warn!("cannot allow vault assets for {root}: {e}");
        }
        tauri::async_runtime::spawn(async move {
            if let Err(e) = watch::start_for_root(handle, root.clone()).await {
                log::warn!("cannot start watcher for {root}: {e}");
            }
        });
    }

    spawn_search_warmup(app.clone());
    index_cache::spawn_keeper(app.clone());

    // Periodic background sync + scheduled AI conversations + scheduled backup loop.
    let bg_handle = app.clone();
    let _ = std::thread::Builder::new()
        .name("brulion-bg-sync".to_string())
        .spawn(move || {
            use tauri::Emitter;
            // Fire `app_start` reactive vault rules once shortly after startup.
            std::thread::sleep(std::time::Duration::from_secs(2));
            tauri::async_runtime::block_on(automation::dispatch_vault_event_for_app(
                bg_handle.clone(),
                automation::VaultEventInput {
                    trigger: paths::VaultRuleTriggerKind::AppStart,
                    ..automation::VaultEventInput::default()
                },
            ));
            let mut tick: u64 = 0;
            loop {
                std::thread::sleep(std::time::Duration::from_secs(30));
                tick = tick.wrapping_add(1);
                tauri::async_runtime::block_on(sync::run_scheduled_sync_if_due(bg_handle.clone()));
                tauri::async_runtime::block_on(automation::run_due_schedules_background(
                    bg_handle.clone(),
                ));
                if tick.is_multiple_of(2) {
                    let state = bg_handle.state::<Mutex<AppBackend>>();
                    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                    if backend.active_vault_path().is_some()
                        && backend
                            .dispatch("backups.runScheduled", serde_json::json!({}))
                            .is_ok()
                    {
                        for ev in backend.drain_events() {
                            let _ = bg_handle.emit(rpc::SHELL_EVENT, ev);
                        }
                    }
                }
            }
        });

    tray::setup(app);
    platform_desktop::setup(app);
    webview_recovery::setup(app);
    ipc_runtime.start_if_desktop(app.clone(), remote_control);

    // Register deep-link listener (`brulion://open`, `new`, `capture`, `pair`, `today`).
    {
        use tauri_plugin_deep_link::DeepLinkExt;
        if let Ok(Some(initial)) = app.deep_link().get_current() {
            let urls: Vec<String> = initial.into_iter().map(|u| u.to_string()).collect();
            if !urls.is_empty() {
                platform_desktop::handle_incoming_urls(app, &urls);
            }
        }
        let dl_cb_handle = app.clone();
        app.deep_link().on_open_url(move |event| {
            let urls: Vec<String> = event.urls().into_iter().map(|u| u.to_string()).collect();
            if !urls.is_empty() {
                platform_desktop::handle_incoming_urls(&dl_cb_handle, &urls);
            }
        });
    }
    timeline.mark("after-ready");
    timeline.log("startup: setup");
}

/// How long one step of the full-text index warm-up holds the backend (commands wait at most
/// this long behind it) and the pause between steps.
const SEARCH_WARMUP_STEP_MS: u64 = 8;
const SEARCH_WARMUP_PAUSE: std::time::Duration = std::time::Duration::from_millis(4);
/// The warm-up starts after the first paint has had its turn at the backend.
const SEARCH_WARMUP_DELAY: std::time::Duration = std::time::Duration::from_millis(1500);

/// Builds the full-text index the notebook's open left for later
/// ([`AppBackend::warm_search_index`]) in short steps on a thread of its own, so it is complete
/// before the first search without holding up the start. A search before then builds what is
/// missing itself.
fn spawn_search_warmup<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    let _ = std::thread::Builder::new()
        .name("brulion-search-warmup".to_owned())
        .spawn(move || {
            std::thread::sleep(SEARCH_WARMUP_DELAY);
            let started = std::time::Instant::now();
            let mut steps = 0_u32;
            loop {
                let Some(state) = app.try_state::<Mutex<AppBackend>>() else {
                    return;
                };
                let more = state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .warm_search_index(SEARCH_WARMUP_STEP_MS);
                steps += 1;
                if !more {
                    break;
                }
                std::thread::sleep(SEARCH_WARMUP_PAUSE);
            }
            if steps > 1 {
                startup::emit(&format!(
                    "startup: full-text index built in the background in {steps} steps ({:.0} ms)",
                    started.elapsed().as_secs_f64() * 1000.0
                ));
            }
        });
}

/// Sanity checks of `tauri.conf.json`, capabilities, and `docs/TAURI.md` against the IPC contract.
#[cfg(test)]
mod config_tests {
    use serde_json::Value;

    fn json(src: &str) -> Value {
        serde_json::from_str(src).expect("valid JSON")
    }

    fn conf() -> Value {
        json(include_str!("../tauri.conf.json"))
    }

    fn permissions(cap: &Value) -> Vec<String> {
        cap["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| match p {
                Value::String(s) => s.clone(),
                other => other["identifier"].as_str().unwrap().to_string(),
            })
            .collect()
    }

    /// Same parsing as tauri-plugin-http's scope entries (`src/scope.rs`).
    fn http_pattern(s: &str) -> urlpattern::UrlPattern {
        let mut init =
            urlpattern::UrlPatternInit::parse_constructor_string::<regex::Regex>(s, None)
                .unwrap_or_else(|e| panic!("{s}: {e}"));
        if init.search.as_ref().is_none_or(|p| p.is_empty()) {
            init.search = Some("*".into());
        }
        if init.hash.as_ref().is_none_or(|p| p.is_empty()) {
            init.hash = Some("*".into());
        }
        if init
            .pathname
            .as_ref()
            .is_none_or(|p| p.is_empty() || p == "/")
        {
            init.pathname = Some("*".into());
        }
        urlpattern::UrlPattern::parse(init, Default::default())
            .unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    #[test]
    fn http_scope_allows_user_configured_sync_servers() {
        let cap = json(include_str!("../capabilities/default.json"));
        let http = cap["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["identifier"] == "http:default")
            .expect("http:default with a scope");
        let patterns: Vec<_> = http["allow"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| http_pattern(e["url"].as_str().unwrap()))
            .collect();
        let allowed = |u: &str| {
            let url = url::Url::parse(u).unwrap();
            patterns.iter().any(|p| {
                p.test(urlpattern::UrlPatternMatchInput::Url(url.clone()))
                    .unwrap_or_default()
            })
        };
        for ok in [
            "https://cloud.example.com/remote.php/dav/files/jan/Brulion/Zażółć.md",
            "https://nc.local:8443/remote.php/dav/",
            "http://127.0.0.1:8384/rest/system/status",
            "http://localhost:8384/rest/db/status?folder=abcd-1234",
            "http://192.168.1.10/remote.php/dav/",
        ] {
            assert!(allowed(ok), "{ok}");
        }
        for denied in ["file:///etc/passwd", "ftp://example.com/x"] {
            assert!(!allowed(denied), "{denied}");
        }
    }

    #[test]
    fn capabilities_cover_the_plugins() {
        let all = permissions(&json(include_str!("../capabilities/default.json")));
        for p in [
            "core:default",
            "core:window:allow-start-dragging",
            "deep-link:default",
            "notification:default",
            "dialog:default",
            "opener:default",
            "os:default",
            "http:default",
            "brulion-android:default",
        ] {
            assert!(all.contains(&p.to_string()), "default.json lacks {p}");
        }
        let desktop = json(include_str!("../capabilities/desktop.json"));
        assert!(permissions(&desktop).contains(&"window-state:default".to_string()));
        assert!(permissions(&desktop).contains(&"global-shortcut:default".to_string()));
        assert_eq!(
            desktop["platforms"],
            serde_json::json!(["linux", "macOS", "windows"])
        );
        let mobile = json(include_str!("../capabilities/mobile.json"));
        assert_eq!(mobile["platforms"], serde_json::json!(["android", "iOS"]));
        for cap in [&desktop, &mobile] {
            assert_eq!(
                cap["windows"],
                serde_json::json!([crate::tray::MAIN_WINDOW])
            );
        }
    }

    #[test]
    fn preview_windows_have_no_capability_grants() {
        for (name, raw) in [
            ("default.json", include_str!("../capabilities/default.json")),
            ("desktop.json", include_str!("../capabilities/desktop.json")),
            ("mobile.json", include_str!("../capabilities/mobile.json")),
        ] {
            let cap = json(raw);
            assert!(
                cap.get("remote").is_none(),
                "{name} must not grant remote origins Tauri IPC access"
            );
            let windows = cap["windows"]
                .as_array()
                .unwrap_or_else(|| panic!("{name} lacks windows array"));
            for win in windows {
                let label = win.as_str().unwrap_or_default();
                assert_ne!(label, "*", "{name} must not use wildcard window label");
                assert!(
                    !label.starts_with(crate::platform_desktop::CODE_PREVIEW_WINDOW_PREFIX)
                        && !label.contains("preview"),
                    "{name} must never grant capabilities to preview windows: {label}"
                );
            }
        }
    }

    #[test]
    fn main_window_and_identity() {
        let c = conf();
        assert_eq!(c["identifier"], "io.github.januszbit.brulion");
        assert_eq!(c["productName"], "Brulion");
        assert_eq!(c["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(
            c["build"]["beforeDevCommand"],
            serde_json::json!({ "script": "npm run dev", "cwd": "../web" })
        );
        assert_eq!(
            c["build"]["beforeBuildCommand"],
            serde_json::json!({ "script": "npm run build", "cwd": "../web" })
        );
        assert_eq!(c["build"]["devUrl"], "http://localhost:1420");
        assert_eq!(c["build"]["frontendDist"], "../web/dist");
        let w = &c["app"]["windows"][0];
        assert_eq!(w["label"], crate::tray::MAIN_WINDOW);
        assert_eq!(w["visible"], false, "setup shows it unless --hidden");
        assert_eq!(
            (w["width"].as_u64(), w["height"].as_u64()),
            (Some(1200), Some(800))
        );
        assert_eq!(
            (w["minWidth"].as_u64(), w["minHeight"].as_u64()),
            (Some(360), Some(480))
        );
        assert_eq!(c["bundle"]["android"]["minSdkVersion"], 24);
        assert_eq!(c["bundle"]["targets"], "all");
        assert_eq!(
            c["bundle"]["windows"]["webviewInstallMode"]["type"],
            "downloadBootstrapper"
        );
        assert_eq!(c["bundle"]["windows"]["nsis"]["installMode"], "currentUser");
        assert_eq!(c["bundle"]["macOS"]["minimumSystemVersion"], "11.0");
        assert_eq!(c["app"]["security"]["assetProtocol"]["enable"], true);
    }

    #[test]
    fn android_config_avoids_embedding_512px_rgba_window_icon() {
        let android = json(include_str!("../tauri.android.conf.json"));
        let icons = android["bundle"]["icon"]
            .as_array()
            .expect("tauri.android.conf.json bundle.icon array");
        assert_eq!(icons, &[serde_json::json!("icons/32x32.png")]);
    }

    #[test]
    fn release_builds_do_not_abort_on_panic() {
        // A panicking command/plugin/watcher thread must not kill the app with unsaved edits.
        let cargo = include_str!("../Cargo.toml");
        assert!(
            !cargo
                .lines()
                .map(str::trim)
                .any(|l| l.starts_with("panic") && l.contains("abort"))
        );
    }

    #[test]
    fn documented_events_and_commands_match_the_code() {
        let doc = include_str!("../../docs/TAURI.md");
        for name in [
            crate::rpc::SHELL_EVENT,
            crate::watch::EVENT,
            crate::tray::QUIT_EVENT,
            crate::acp_agents::ACP_EVENT,
            crate::platform_desktop::DEEP_LINK_EVENT,
            crate::platform_desktop::TRAY_ACTION_EVENT,
            crate::ipc_server::IPC_UI_REQUEST_EVENT,
            crate::ipc_server::IPC_ACTION_EVENT,
            crate::local_ai::LOCAL_MODEL_PROGRESS_EVENT,
            crate::ai::AI_STREAM_EVENT,
            crate::speech::SPEECH_PROGRESS_EVENT,
            crate::speech::DICTATION_UPDATE_EVENT,
        ] {
            assert!(
                doc.contains(&format!("`{name}`")),
                "{name} not in docs/TAURI.md"
            );
        }
        for cmd in [
            "rpc",
            "backup_reveal_file",
            "default_vault_dir",
            "allow_vault_assets",
            "watch_start",
            "watch_stop",
            "set_close_to_tray",
            "quit_app",
            "show_main_window",
            "sync_get_config",
            "sync_save_config",
            "sync_test_connection",
            "sync_run_now",
            "sync_cancel",
            "sync_get_pending_deletions",
            "sync_resolve_deletion_guard",
            "sync_get_history",
            "sync_clear_history",
            "sync_keychain_status",
            "ai_get_config",
            "ai_save_config",
            "ai_test_connection",
            "ai_send_message",
            "ai_local_models_status",
            "ai_local_model_download",
            "ai_local_model_pause",
            "ai_local_model_delete",
            "ai_local_model_add_custom",
            "ai_local_model_set_projector",
            "ai_local_stop_server",
            "ai_send_message_stream",
            "ai_cancel_stream",
            "ai_apply_proposed_change",
            "ai_build_report",
            "acp_share_status",
            "acp_share_start",
            "acp_share_stop",
            "acp_share_create_pairing_code",
            "acp_share_revoke_device",
            "acp_share_update_scopes",
            "acp_remote_overview",
            "acp_remote_thread_read",
            "acp_remote_thread_send",
            "acp_remote_thread_start",
            "acp_remote_thread_stop",
            "acp_remote_thread_answer",
            "acp_remote_thread_option",
            "acp_remote_thread_resume",
            "acp_remote_project_branches",
            "acp_remote_project_changes",
            "semantic_models_status",
            "semantic_model_download",
            "semantic_model_pause",
            "semantic_model_delete",
            "speech_models_status",
            "speech_model_download",
            "speech_model_pause",
            "speech_model_delete",
            "speech_transcribe_file",
            "speech_dictation_start",
            "speech_dictation_push_pcm",
            "speech_dictation_stop",
            "io_list_capabilities",
            "io_run_import",
            "io_analyze_csv_file",
            "io_run_export",
            "publish_preview",
            "publish_to_folder",
            "publish_list_targets",
            "publish_save_target",
            "publish_delete_target",
            "publish_test_target",
            "publish_run_target",
            "publish_unpublish_target",
            "cloud_mstodo_start_auth",
            "cloud_mstodo_poll_auth",
            "cloud_mstodo_cancel_auth",
            "cloud_mstodo_import",
            "cloud_onenote_list_notebooks",
            "cloud_onenote_import",
            "cloud_todoist_verify",
            "cloud_todoist_import",
            "cloud_airtable_list_bases",
            "cloud_airtable_list_tables",
            "cloud_airtable_import",
            "clipper_get_status",
            "clipper_install_host",
            "clipper_uninstall_host",
            "clipper_save_config",
            "clipper_preview_clip",
            "github_get_config",
            "github_save_config",
            "github_test_connection",
            "github_sync_now",
            "github_local_changes",
            "github_commit_changes",
            "github_clone_as_vault",
            "caldav_get_config",
            "caldav_save_config",
            "caldav_test_connection",
            "caldav_sync_now",
            "caldav_list_events",
            "caldav_create_event",
            "caldav_update_event",
            "caldav_delete_event",
            "caldav_rsvp_event",
            "syncthing_get_config",
            "syncthing_save_config",
            "syncthing_status",
            "syncthing_write_stignore",
            "schedule_list",
            "schedule_save",
            "schedule_delete",
            "schedule_run_now",
            "schedule_check_due",
            "webhook_list",
            "webhook_save",
            "webhook_delete",
            "webhook_set_listener",
            "webhook_test_trigger",
            "ext_vm_list",
            "ext_vm_render_view",
            "ext_vm_dispatch_action",
            "ext_vm_run_command",
            "ext_vm_eval_console",
            "ext_vm_exercises_search",
            "code_projects_list",
            "code_projects_add",
            "code_projects_remove",
            "code_git_status",
            "code_git_diff",
            "code_git_stage",
            "code_git_discard",
            "code_git_commit",
            "code_git_switch_branch",
            "code_git_checkpoint",
            "code_files_list",
            "code_file_read",
            "code_terminal_exec",
            "acp_discover_agents",
            "acp_session_start",
            "acp_session_send",
            "acp_session_respond_permission",
            "acp_session_stop",
            "acp_session_poll",
            "agent_usage_summary",
            "agent_limits_status",
            "secret_drop_create",
            "secret_drop_list_or_discard",
            "acp_devices_manage",
            "pdf_inspect",
            "pdf_add_annotation",
            "media_inspect",
            "media_save_transcript",
            "webpicture_download",
            "docscan_to_pdf",
            "semantic_status",
            "semantic_reindex",
            "semantic_search",
            "reminders_status",
            "reminders_preview_sound",
            "reminders_send_test",
            "reminders_dismiss_missed",
            "diag_get_logs",
            "diag_set_detailed",
            "diag_clear_logs",
            "diag_export_logs",
            "diag_log_event",
            "desktop_get_settings",
            "desktop_save_settings",
            "desktop_take_pending_deep_links",
            "desktop_open_page_window",
            "desktop_open_quick_capture",
            "desktop_open_tray_calendar",
            "desktop_return_to_main",
            "app_check_update",
            "app_dismiss_update",
            "ipc_get_status",
            "ipc_set_enabled",
            "ipc_ui_reply",
            "ipc_report_ui_state",
            "ipc_take_pending_actions",
            "webview_recovery_take",
            "clipboard_copy_secret",
        ] {
            assert!(
                doc.contains(&format!("| `{cmd}` |")),
                "{cmd} not in docs/TAURI.md"
            );
        }
        // The contract's size as the document states it is the method table's.
        let methods = crate::rpc::RPC_METHODS.len();
        assert!(
            doc.contains(&format!("{methods}-method")),
            "docs/TAURI.md does not say the contract has {methods} methods"
        );
    }

    #[test]
    fn all_tauri_event_names_are_valid_tauri_v2_identifiers() {
        // Tauri v2 strictly allows only [A-Za-z0-9\-/:_] in event names (dots fail with
        // IllegalEventName at runtime). Guard every emitted event constant here.
        for name in [
            crate::rpc::SHELL_EVENT,
            crate::watch::EVENT,
            crate::tray::QUIT_EVENT,
            crate::acp_agents::ACP_EVENT,
            crate::platform_desktop::DEEP_LINK_EVENT,
            crate::platform_desktop::TRAY_ACTION_EVENT,
            crate::ipc_server::IPC_UI_REQUEST_EVENT,
            crate::ipc_server::IPC_ACTION_EVENT,
            crate::local_ai::LOCAL_MODEL_PROGRESS_EVENT,
            crate::ai::AI_STREAM_EVENT,
            crate::speech::SPEECH_PROGRESS_EVENT,
            crate::speech::DICTATION_UPDATE_EVENT,
            crate::automation::AUTOMATION_RULE_FIRED_EVENT,
            crate::automation::SCHEDULE_RAN_EVENT,
            crate::code_pty::EVENT_TERMINAL_OUTPUT,
            crate::services::MCP_STATUS_EVENT,
            crate::services::HOOK_SERVER_STATUS_EVENT,
            crate::sync::SYNC_PROGRESS_EVENT,
        ] {
            assert!(
                !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '/' | ':' | '_')),
                "Tauri v2 illegal event name: `{name}`"
            );
        }
    }

    #[test]
    fn csp_allows_what_the_frontend_needs() {
        let c = conf();
        for key in ["csp", "devCsp"] {
            let csp = &c["app"]["security"][key];
            let has = |directive: &str, source: &str| {
                csp[directive]
                    .as_str()
                    .unwrap_or_else(|| panic!("{key} lacks {directive}"))
                    .split_whitespace()
                    .any(|s| s == source)
            };
            for src in ["ipc:", "http://ipc.localhost", "https:", "http:"] {
                assert!(has("connect-src", src), "{key} connect-src {src}");
            }
            for src in ["asset:", "http://asset.localhost", "data:", "blob:"] {
                assert!(has("img-src", src), "{key} img-src {src}");
            }
            for src in [
                "'self'",
                "blob:",
                "asset:",
                "http://asset.localhost",
                "https:",
                "http:",
            ] {
                assert!(has("frame-src", src), "{key} frame-src {src}");
            }
            assert!(has("media-src", "asset:") && has("media-src", "http://asset.localhost"));
            assert!(
                has("style-src", "'unsafe-inline'"),
                "CodeMirror inline styles"
            );
            assert!(has("script-src", "'wasm-unsafe-eval'"));
            assert!(!has("script-src", "'unsafe-eval'"));
        }
        // Tauri must not add nonces to style-src, or 'unsafe-inline' would be ignored.
        assert_eq!(
            c["app"]["security"]["dangerousDisableAssetCspModification"],
            serde_json::json!(["style-src"])
        );
    }
}
