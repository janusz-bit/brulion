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

use std::sync::{Arc, Mutex};

use tauri::{Emitter, Listener, Manager};

pub mod acp_agents;
mod acp_delivery;
mod acp_remote_stream;
pub mod ai;
mod asked_once;
pub mod automation;
pub mod backend;
pub mod blood_engine;
pub mod clipper;
pub mod cloud_import;
pub mod code_mode;
pub mod code_pty;
pub mod code_tools;
pub mod commands;
pub mod diagnostics;
#[cfg(feature = "e2e")]
pub mod e2e_control;
pub mod extension_timers;
mod extensions_ai;
pub mod extensions_vm;
pub mod gym_photo_cache;
pub mod image_actions;
pub mod index_cache;
pub mod integrations;
pub mod io_publish;
pub mod ipc_server;
pub mod keychain;
pub mod legacy_qt;
pub mod link_preview;
pub mod local_ai;
#[cfg(target_os = "linux")]
pub mod media_linux;
pub mod media_semantic;
pub mod notebook_windows;
pub mod offline_archive;
pub mod paths;
pub mod platform_desktop;
pub mod process_memory;
pub mod reactions;
pub mod reminders;
pub mod remote_threads;
pub mod rpc;
pub mod scan_pdf;
pub mod secret_clipboard;
mod send_failure;
pub mod services;
pub mod shell;
pub mod speech;
pub mod startup;
pub mod sync;
pub mod tray;
#[cfg(target_os = "macos")]
mod typed_text_macos;
pub mod vault_os_actions;
pub mod watch;
pub mod webview_capture;
pub mod webview_memory;
pub mod webview_presentation;
pub mod webview_privacy;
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
    // Before the first window: WebKit reads it once.
    #[cfg(target_os = "macos")]
    typed_text_macos::keep_dashes_and_quotes();
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Debug);
    }

    let cli_args: Vec<String> = std::env::args().collect();

    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default();

    #[cfg(desktop)]
    {
        use tauri_plugin_window_state::StateFlags;
        let mut window_state = tauri_plugin_window_state::Builder::new()
            .with_state_flags(StateFlags::all().difference(StateFlags::VISIBLE));
        if tray::should_skip_window_state_for_start(&cli_args) {
            // `--size WxH` asks for a one-off size for this run; skip restoring saved main-window
            // state on startup (whose `maximize()` runs asynchronously on macOS and would race
            // `--size` while the main window waits for first paint).
            window_state = window_state.with_denylist(&[tray::MAIN_WINDOW]);
        }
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
            .plugin(window_state.build())
            .on_window_event(tray::on_window_event);
    }

    #[cfg(target_os = "macos")]
    {
        builder = builder
            .menu(tray::app_menu)
            .on_menu_event(tray::on_app_menu_event);
    }

    #[cfg(target_os = "android")]
    {
        // Used from Rust only for `content://` URI handling on Android; no JS permissions.
        builder = builder.plugin(tauri_plugin_fs::init());
    }

    #[cfg(mobile)]
    {
        // The activity pauses (the app goes to the background, where the system may end it at
        // any time): the device store and the index cache are written now.
        builder = builder.on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Suspended) {
                index_cache::save_now(window.app_handle());
            }
        });
    }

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
        .manage(tray::TrayState::default())
        .manage(notebook_windows::NotebookWindows::default())
        .manage(tray::StartupWindowState::default())
        .manage(diagnostics::DiagnosticsRuntime::default())
        .manage(platform_desktop::DesktopRuntime::default())
        .manage(webview_recovery::WebviewRecovery::default())
        .manage(extensions_vm::ExtensionsVmRuntime::new())
        .manage(cloud_import::CloudImportRuntime::new())
        .manage(code_pty::PtyTerminalRuntime::new())
        .manage(remote_threads::RemoteTerminalRuntime::new())
        .manage(local_ai::LocalLlamaRuntime::default())
        .manage(ai::AiStreamRuntime::default())
        .manage(speech::SpeechDictationRuntime::default())
        .on_page_load(|webview, load| {
            if webview.label() == tray::MAIN_WINDOW
                && matches!(load.event(), tauri::webview::PageLoadEvent::Started)
            {
                webview
                    .state::<extensions_vm::ExtensionsVmRuntime>()
                    .questions_lost();
            }
        })
        // Every IPC command waits for `.setup(...)` (`startup::gated_handler`): the notebook is
        // opened on a background thread while the WebView loads. External Code preview windows
        // (`code-preview-*`) are unconditionally rejected before reaching any command handler, and
        // so is a note's window that asks something about another notebook than its own.
        .invoke_handler(window_guarded_handler(startup::gated_handler(
            tauri::generate_handler![
                commands::rpc,
                notebook_windows::notebook_window_saved,
                commands::backup_reveal_file,
                shell::default_vault_dir,
                shell::allow_vault_assets,
                watch::watch_start,
                watch::watch_stop,
                tray::set_close_to_tray,
                tray::quit_app,
                tray::quit_hold,
                tray::quit_request,
                tray::window_hold,
                tray::show_main_window,
                tray::desktop_get_startup_theme,
                tray::desktop_mark_first_paint,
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
                extensions_vm::ext_vm_unload_live,
                extensions_vm::ext_vm_approve_ephemeral,
                extensions_vm::ext_vm_reject_ephemeral,
                extensions_vm::ext_vm_export_ephemeral,
                extensions_vm::ext_vm_blood_status,
                extensions_vm::ext_vm_blood_scratch_reset,
                extensions_vm::ext_vm_list_timers,
                extensions_vm::ext_vm_stop_timer,
                extensions_vm::ext_vm_exercises_search,
                reactions::ext_vm_report_window,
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
                acp_agents::acp_agents_manage,
                acp_agents::acp_session_start,
                acp_agents::acp_session_send,
                acp_agents::acp_session_set_option,
                acp_agents::acp_session_queue,
                acp_agents::acp_session_resume_queue,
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
                acp_agents::acp_share_configure,
                acp_agents::acp_share_start,
                acp_agents::acp_share_stop,
                acp_agents::acp_share_create_pairing_code,
                acp_agents::acp_share_revoke_device,
                acp_agents::acp_share_update_scopes,
                remote_threads::acp_thread_session,
                remote_threads::acp_thread_send,
                acp_agents::acp_message_delivery,
                acp_agents::acp_message_take_back,
                remote_threads::acp_thread_set_notes_access,
                remote_threads::acp_thread_delegate,
                remote_threads::acp_remote_overview,
                remote_threads::acp_remote_thread_read,
                remote_threads::acp_remote_thread_send,
                remote_threads::acp_remote_thread_picture,
                remote_threads::acp_remote_thread_start,
                remote_threads::acp_remote_thread_stop,
                remote_threads::acp_remote_thread_answer,
                remote_threads::acp_remote_thread_option,
                remote_threads::acp_remote_thread_resume,
                remote_threads::acp_remote_thread_delete,
                remote_threads::acp_remote_thread_rename,
                remote_threads::acp_remote_project_branches,
                remote_threads::acp_remote_project_changes,
                remote_threads::acp_remote_terminal_open,
                remote_threads::acp_remote_terminal_input,
                remote_threads::acp_remote_terminal_resize,
                remote_threads::acp_remote_terminal_snapshot,
                remote_threads::acp_remote_terminal_close,
                remote_threads::acp_device_publish_status,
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
                reminders::reminders_android_caldav_alarms,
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
                image_actions::vault_copy_image,
                image_actions::vault_share_image,
                image_actions::vault_save_image_copy,
                image_actions::vault_reveal_image,
                vault_os_actions::vault_reveal_path,
                vault_os_actions::vault_open_external_file,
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
                gym_photo_cache::gym_photo_cache_resolve,
                gym_photo_cache::gym_photo_cache_status,
                gym_photo_cache::gym_photo_cache_clear,
                link_preview::link_preview_fetch,
                link_preview::link_preview_cache_status,
                link_preview::link_preview_cache_clear,
                offline_archive::offline_archive_url,
                blood_engine::blood_engine_status,
            ],
        )))
        .setup(move |app| {
            let startup_guard = app.state::<startup::StartupGate>().begin_setup();
            let mut timeline = startup::StartupTimeline::new();
            timeline.set_offset(startup::since_process_start());
            // Before the page can take any input: no form autofill or saved passwords on disk,
            // and apply Linux WebKitGTK presentation settings before the first frame renders.
            if let Some(main) = app.get_webview_window(tray::MAIN_WINDOW) {
                webview_privacy::harden(&main);
                webview_privacy::forget_stored_form_data(&main);
                webview_presentation::configure_webview(&main);
            }
            #[cfg(target_os = "android")]
            if let Ok(data_dir) = app.path().app_data_dir() {
                keychain::set_android_data_dir(data_dir);
            }
            // On Android `app_config_dir()` is `Context.getDataDir()` (the parent of `filesDir`).
            // The Kotlin plugin reads `shell-state.json` and `secrets/automation-keys.json` from
            // this same folder while the app is closed (`Automation.appConfigDir`, used by
            // `AutomationReceiver`): moving them means moving that reader too.
            let state_path = app
                .path()
                .app_config_dir()
                .or_else(|_| app.path().app_data_dir())
                .ok()
                .map(|dir| paths::vault_state_path(&dir));
            // `shell-state.json` is read and parsed once; each runtime gets its own section.
            let startup_state = paths::StartupShellState::load(state_path.as_deref());
            // Configure the hidden main window with the persisted theme's ground colour and arm
            // the bounded safety fallback timer so the window reveals only after first paint.
            tray::prepare_main_window_at_start(app.handle(), startup_state.vault.settings.as_ref());
            #[cfg(target_os = "macos")]
            tray::install_macos_terminate_handler(app.handle());
            // Keep native window backgrounds synced whenever `ThemeChanged` is emitted, and keep
            // the desktop tray menu synced whenever lock state, active vault, or UI language changes.
            let theme_sync_handle = app.handle().clone();
            app.listen_any(rpc::SHELL_EVENT, move |event| {
                let Ok(shell_event) = serde_json::from_str::<rpc::ShellEvent>(event.payload())
                else {
                    return;
                };
                match shell_event {
                    rpc::ShellEvent::ThemeChanged {
                        dark,
                        new_look,
                        theme_mode,
                        light_surface,
                        dark_surface,
                        ..
                    } => {
                        tray::apply_theme_background_to_app_windows(
                            &theme_sync_handle,
                            dark,
                            new_look,
                            theme_mode,
                            &light_surface,
                            &dark_surface,
                        );
                    }
                    rpc::ShellEvent::LockChanged { locked } => {
                        #[cfg(any(desktop, test))]
                        if locked
                            && let Some(tray_state) =
                                theme_sync_handle.try_state::<tray::TrayState>()
                        {
                            tray_state.clear_recent_page_ids();
                        }
                        #[cfg(not(any(desktop, test)))]
                        let _ = locked;
                        tray::schedule_refresh_tray(&theme_sync_handle, None);
                    }
                    rpc::ShellEvent::VaultChanged { .. } => {
                        tray::schedule_refresh_tray(&theme_sync_handle, None);
                    }
                    rpc::ShellEvent::SettingsChanged { settings } => {
                        #[cfg(any(desktop, test))]
                        let changed = theme_sync_handle
                            .try_state::<tray::TrayState>()
                            .is_none_or(|s| s.language() != settings.language);
                        #[cfg(not(any(desktop, test)))]
                        let changed = false;
                        if changed {
                            tray::schedule_refresh_tray(
                                &theme_sync_handle,
                                Some(settings.language),
                            );
                        }
                    }
                    _ => {}
                }
            });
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
            if let Ok(cache_dir) = app.path().app_cache_dir() {
                extensions_vm::sweep_stale_scratch_dirs(&cache_dir);
            }
            let gym_photo_cache_fallback = app
                .path()
                .app_cache_dir()
                .or_else(|_| app.path().app_data_dir())
                .ok();
            let gym_photo_cache_runtime = gym_photo_cache::GymPhotoCacheRuntime::new(
                gym_photo_cache::cache_dir_for_device_state(
                    device_state.as_ref(),
                    gym_photo_cache_fallback.as_deref(),
                ),
            );
            let link_preview_cache_runtime = link_preview::LinkPreviewCacheRuntime::new(
                link_preview::cache_dir_for_device_state(
                    device_state.as_ref(),
                    gym_photo_cache_fallback.as_deref(),
                ),
            );
            let docs_base_dir = app
                .path()
                .app_data_dir()
                .or_else(|_| app.path().app_config_dir())
                .ok();
            // Reminder delivery/missed state (`LocalStore`) stays under `app_data_dir()` so
            // existing users keep their reminder history; CalDAV calendar caches are resolved
            // separately from `backend.state_dir()` via `integrations::caldav_state_dir`.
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
                    let mut backend_timeline = startup::StartupTimeline::new();
                    let backend = AppBackend::with_persisted_and_legacy_timed(
                        state_path,
                        vault_state,
                        default_vault,
                        docs_base_dir,
                        Some(legacy_qt_source),
                        device_state,
                        &mut backend_timeline,
                    );
                    // Before the gate opens and off the main thread: no image of the notebook,
                    // the gym photo cache, or the link preview thumbnail cache is ever refused by
                    // the asset protocol.
                    allow_startup_asset_scopes(
                        &handle,
                        &backend,
                        &gym_photo_cache_runtime,
                        &link_preview_cache_runtime,
                    );
                    backend_timeline.mark("asset-scopes");
                    timeline.mark("backend");
                    if let Some(dir) = backend.device_state_dir() {
                        log::info!("device state: {dir}");
                    }
                    if let Some(summary) = backend.index_load_summary() {
                        startup::emit(&format!("startup: index: {summary}"));
                    }
                    backend_timeline.log("startup: backend");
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
                                gym_photo_cache: gym_photo_cache_runtime,
                                link_preview_cache: link_preview_cache_runtime,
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
        .run(|app, event| match event {
            #[cfg(desktop)]
            tauri::RunEvent::ExitRequested { api, code, .. } => {
                tray::on_exit_requested(app, code, || api.prevent_exit());
            }
            // The app ends: the open notebook's index cache is written, and the write waited
            // for, so the next start parses nothing again.
            tauri::RunEvent::Exit => {
                cleanup_on_exit(app);
            }
            _ => {}
        });
}

fn cleanup_on_exit<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    #[cfg(target_os = "macos")]
    tray::clear_macos_terminate_handler();
    // First, and before anything that waits: plaintext secrets must not outlive the app.
    if let Some(acp) = app.try_state::<acp_agents::AcpAgentsRuntime>() {
        acp.close_secret_drops();
    }
    if let Some(local_ai) = app.try_state::<local_ai::LocalLlamaRuntime>() {
        local_ai.stop_all();
    }
    app.state::<remote_threads::RemoteTerminalRuntime>()
        .close_all();
    if let Some(acp) = app.try_state::<acp_agents::AcpAgentsRuntime>() {
        acp.keep_conversations_on_exit(app);
        // (After what must be saved: it waits for the server to end.)
        acp.end_sharing_on_exit();
    }
    index_cache::on_exit(app);
    if let Some(diag) = app.try_state::<diagnostics::DiagnosticsRuntime>() {
        diag.end_session();
    }
}

/// What a window may call, before any command runs: an external preview nothing
/// ([`preview_isolated_handler`]), a note's window whose notebook is not the open one only what is
/// about the app ([`notebook_windows::notebook_bound_handler`]).
fn window_guarded_handler<R, F>(
    handler: F,
) -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static
where
    R: tauri::Runtime,
    F: Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static,
{
    preview_isolated_handler(notebook_windows::notebook_bound_handler(handler))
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
    gym_photo_cache: gym_photo_cache::GymPhotoCacheRuntime,
    link_preview_cache: link_preview::LinkPreviewCacheRuntime,
}

/// Lets the WebView load the open notebook's files, the gym photo cache, and cached link preview
/// thumbnails through the asset protocol. Runs on the `brulion-startup` thread before the gate
/// opens, so the first journal's images never meet a scope that is not there yet, and the main
/// thread does not wait for it.
fn allow_startup_asset_scopes<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    backend: &AppBackend,
    gym_photo_cache: &gym_photo_cache::GymPhotoCacheRuntime,
    link_preview_cache: &link_preview::LinkPreviewCacheRuntime,
) {
    if let Some(root) = backend.active_vault_path()
        && let Err(e) = shell::allow_vault_assets_sync(app, root)
    {
        log::warn!("cannot allow vault assets for {root}: {e}");
    }
    if let Err(e) = gym_photo_cache.allow_asset_scope(app) {
        log::warn!("cannot allow gym photo cache assets: {e}");
    }
    if let Err(e) = link_preview_cache.allow_asset_scope(app) {
        log::warn!("cannot allow link preview thumbnail assets: {e}");
    }
}

/// Manages every runtime state the app's commands read with `app.state::<…>()`, before the
/// startup gate opens, and starts nothing that can wait: only the reminder runtime (a thread of
/// its own on a computer, nothing on Android) starts here, because it is the managed state.
/// Marks `reminders` and `services` on `timeline` (the names of the `startup: setup:` line).
/// Returns the notebook that was open.
fn manage_runtime_state<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    mut backend: AppBackend,
    runtimes: SetupRuntimes,
    reminders_store_dir: Option<std::path::PathBuf>,
    timeline: &mut startup::StartupTimeline,
) -> Option<String> {
    let SetupRuntimes {
        integrations: integrations_state,
        automation: automation_runtime,
        services: services_runtime,
        code_mode: code_mode_runtime,
        acp: acp_runtime,
        gym_photo_cache: gym_photo_cache_runtime,
        link_preview_cache: link_preview_cache_runtime,
    } = runtimes;
    if let Some(close_to_tray) = app.try_state::<tray::CloseToTray>() {
        close_to_tray.set_enabled(backend.close_to_tray());
    }
    let initial_vault = backend.active_vault_path().map(str::to_owned);
    app.state::<notebook_windows::NotebookWindows>()
        .started_with(initial_vault.as_deref());
    let caldav_state_dir = integrations::caldav_state_dir(app, &backend);
    let windows = app.clone();
    backend.set_tell_windows(Box::new(move |event| {
        let _ = windows.emit(rpc::SHELL_EVENT, event);
    }));
    // The reactions of extensions hear of the notebook from here on: the notebook that is open
    // already, and what the backend does with it.
    if let Some(vm) = app.try_state::<extensions_vm::ExtensionsVmRuntime>() {
        vm.attach_app(app);
        reactions::connect(app, vm.feed());
        backend.set_reactions(Arc::clone(vm.feed()));
    }
    app.manage(Mutex::new(backend));
    app.manage(Mutex::new(integrations_state));
    let reminder_runtime =
        reminders::ReminderRuntime::start(app.clone(), reminders_store_dir, caldav_state_dir);
    app.manage(reminder_runtime);
    timeline.mark("reminders");
    automation_runtime.set_background_loop_active(true);
    app.manage(automation_runtime);
    app.manage(services_runtime);
    app.manage(code_mode_runtime);
    app.manage(acp_runtime);
    app.manage(gym_photo_cache_runtime);
    app.manage(link_preview_cache_runtime);
    timeline.mark("services");
    initial_vault
}

/// What the start leaves until the gate is open, on the `brulion-startup-services` thread: the
/// local webhook listener, the MCP and Chat Hooks servers (each when it is switched on; the MCP
/// server reads the open notebook, which waits behind a command already holding it) and the
/// device publisher (its status command answers "off" until it is managed). Each reads its
/// settings now, so a change made by a command meanwhile is what starts. Returns the timeline
/// for the `startup: services:` line.
fn start_deferred_services<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> startup::StartupTimeline {
    let mut timeline = startup::StartupTimeline::new();
    timeline.set_offset(startup::since_process_start());
    let automation_runtime = app.state::<automation::AutomationRuntime>();
    let (webhook_enabled, webhook_port) = automation_runtime.persisted_listener_config();
    if webhook_enabled
        && webhook_port >= 1024
        && !automation_runtime.is_listener_running()
        && let Err(e) = automation_runtime.start_listener_for_app(app.clone(), webhook_port)
    {
        log::warn!("cannot auto-start local webhook listener on 127.0.0.1:{webhook_port}: {e}");
    }
    timeline.mark("webhook");
    let services_runtime = app.state::<services::ServicesRuntime>();
    let (mcp_auto_start, hooks_auto_start) = services_runtime.persisted_enabled_flags();
    if mcp_auto_start {
        let _ = services_runtime.apply_mcp(app);
    }
    timeline.mark("mcp");
    if hooks_auto_start {
        let _ = services_runtime.apply_hook_server(app, None);
    }
    timeline.mark("hooks");
    // A phone publishes its own conversations to the computers it is paired with.
    remote_threads::start_device_publisher(app);
    timeline.mark("device-publisher");
    timeline
}

/// The second half of `.setup(...)`, on the main thread once the notebook is open: manages every
/// runtime state ([`manage_runtime_state`]), opens the startup gate at once (running the
/// commands that arrived meanwhile, the first `app.bootstrap` among them), hands the servers
/// that can wait to a thread of their own ([`start_deferred_services`]) and starts what needs
/// the open notebook.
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
    let language = backend.settings_snapshot().language;
    let initial_vault =
        manage_runtime_state(app, backend, runtimes, reminders_store_dir, &mut timeline);
    let services_app = app.clone();
    startup::open_gate_and_defer(
        startup_guard,
        &mut timeline,
        "brulion-startup-services",
        move || start_deferred_services(&services_app).log("startup: services"),
    );

    let mut after_ready = startup::StartupTimeline::new();
    if let Some(root) = initial_vault {
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = watch::start_for_root(handle, root.clone()).await {
                log::warn!("cannot start watcher for {root}: {e}");
            }
        });
    }
    after_ready.mark("watcher");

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
    after_ready.mark("background-threads");

    tray::setup(app, language);
    after_ready.mark("tray");
    platform_desktop::setup(app);
    after_ready.mark("platform");
    webview_recovery::setup(app);
    webview_memory::setup(app);
    after_ready.mark("webview-recovery");
    ipc_runtime.start_if_desktop(app.clone(), remote_control);
    after_ready.mark("remote-control");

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
    after_ready.mark("deep-links");
    timeline.mark("after-ready");
    timeline.log("startup: setup");
    after_ready.log("startup: after-ready");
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
            if let Some(state) = app.try_state::<Mutex<AppBackend>>() {
                state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .release_idle_memory();
            }
            process_memory::schedule_trim("startup-index");
        });
}

/// The order of the cold start around the startup gate (docs/TAURI.md "The cold start").
#[cfg(test)]
mod startup_order_tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use tauri::Manager;

    use super::*;

    /// An app with the state `run` manages before the setup, as far as the setup reads it.
    fn app_before_setup() -> tauri::App<tauri::test::MockRuntime> {
        let app = tauri::test::mock_app();
        app.manage(notebook_windows::NotebookWindows::default());
        app
    }

    fn setup_runtimes() -> SetupRuntimes {
        let shell_state = paths::StartupShellState::load(None);
        SetupRuntimes {
            integrations: integrations::IntegrationsState::from_persisted(
                None,
                shell_state.integrations,
            ),
            automation: automation::AutomationRuntime::from_persisted(
                None,
                shell_state.automation.clone(),
            ),
            services: services::ServicesRuntime::from_persisted(None, shell_state.automation),
            code_mode: code_mode::CodeModeRuntime::from_persisted(None, shell_state.code_mode),
            acp: acp_agents::AcpAgentsRuntime::with_paths(None, None, None),
            gym_photo_cache: gym_photo_cache::GymPhotoCacheRuntime::new(None),
            link_preview_cache: link_preview::LinkPreviewCacheRuntime::new(None),
        }
    }

    /// Which states a command finds when it runs.
    #[derive(Debug, PartialEq, Eq)]
    struct Managed {
        backend: bool,
        integrations: bool,
        reminders: bool,
        automation: bool,
        services: bool,
        code_mode: bool,
        acp: bool,
        gym_photo_cache: bool,
        link_preview_cache: bool,
        device_publisher: bool,
    }

    fn managed<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Managed {
        Managed {
            backend: app.try_state::<Mutex<AppBackend>>().is_some(),
            integrations: app
                .try_state::<Mutex<integrations::IntegrationsState>>()
                .is_some(),
            reminders: app.try_state::<reminders::ReminderRuntime>().is_some(),
            automation: app.try_state::<automation::AutomationRuntime>().is_some(),
            services: app.try_state::<services::ServicesRuntime>().is_some(),
            code_mode: app.try_state::<code_mode::CodeModeRuntime>().is_some(),
            acp: app.try_state::<acp_agents::AcpAgentsRuntime>().is_some(),
            gym_photo_cache: app
                .try_state::<gym_photo_cache::GymPhotoCacheRuntime>()
                .is_some(),
            link_preview_cache: app
                .try_state::<link_preview::LinkPreviewCacheRuntime>()
                .is_some(),
            device_publisher: app
                .try_state::<remote_threads::DevicePublisherRuntime>()
                .is_some(),
        }
    }

    /// A command that arrived while the notebook was opening (the first `app.bootstrap`) runs as
    /// soon as every state commands read with `app.state::<…>()` is managed, before the webhook,
    /// MCP and Chat Hooks servers and the device publisher start; those follow on a thread of
    /// their own. The `startup: setup:` line keeps the phase names the desktop E2E test reads.
    #[test]
    fn queued_commands_run_once_state_is_managed_and_before_the_deferred_services() {
        let app = app_before_setup();
        let handle = app.handle().clone();
        let gate = startup::StartupGate::new();
        let guard = gate.begin_setup();
        let seen = Arc::new(Mutex::new(None));
        {
            let seen = Arc::clone(&seen);
            let handle = handle.clone();
            gate.run_when_ready(move |outcome| {
                assert_eq!(outcome, Ok(()));
                *seen.lock().unwrap() = Some(managed(&handle));
            });
        }

        let mut timeline = startup::StartupTimeline::new();
        for phase in ["config", "runtimes", "backend"] {
            timeline.mark(phase);
        }
        let docs = tempfile::tempdir().expect("tempdir");
        let backend = AppBackend::with_paths(None, None, Some(docs.path().join("docs")));
        let initial_vault =
            manage_runtime_state(&handle, backend, setup_runtimes(), None, &mut timeline);
        assert_eq!(initial_vault, None);
        assert!(
            seen.lock().unwrap().is_none(),
            "no command runs before the gate opens"
        );

        let (services_tx, services_rx) = std::sync::mpsc::channel();
        let services_app = handle.clone();
        let spawned = startup::open_gate_and_defer(
            guard,
            &mut timeline,
            "brulion-startup-services",
            move || {
                let thread = std::thread::current().name().map(str::to_owned);
                services_tx
                    .send((thread, start_deferred_services(&services_app)))
                    .unwrap();
            },
        );
        assert!(spawned);
        timeline.mark("after-ready");

        assert_eq!(
            seen.lock().unwrap().take().expect("the queued command ran"),
            Managed {
                backend: true,
                integrations: true,
                reminders: true,
                automation: true,
                services: true,
                code_mode: true,
                acp: true,
                gym_photo_cache: true,
                link_preview_cache: true,
                device_publisher: false,
            },
            "every state is managed, and the deferred services have not held the command up"
        );
        assert_eq!(
            timeline.phase_names(),
            [
                "config",
                "runtimes",
                "backend",
                "reminders",
                "services",
                "queued-commands",
                "after-ready"
            ]
        );

        let (thread, services) = services_rx
            .recv_timeout(Duration::from_secs(20))
            .expect("the deferred services started");
        assert_eq!(thread.as_deref(), Some("brulion-startup-services"));
        assert_eq!(
            services.phase_names(),
            ["webhook", "mcp", "hooks", "device-publisher"]
        );
        assert!(
            services
                .summary("startup: services")
                .starts_with("startup: services: webhook ")
        );
        assert!(managed(&handle).device_publisher);
    }

    /// The open notebook's images are allowed through the asset protocol on the startup thread,
    /// before the gate opens, not after the first journal has asked for them.
    #[test]
    fn startup_asset_scopes_allow_the_open_notebooks_files() {
        let app = tauri::test::mock_app();
        let handle = app.handle().clone();
        let tmp = tempfile::tempdir().expect("tempdir");
        let vault = tmp.path().join("Notatnik źdźbło");
        std::fs::create_dir_all(vault.join("assets")).expect("vault dir");
        std::fs::write(vault.join("Dziennik.md"), "- ![[gęś.png]]\n").expect("note");
        let image = vault.join("assets/gęś.png");
        std::fs::write(&image, b"\x89PNG\r\n").expect("image");
        let outside = tmp.path().join("obcy.png");
        std::fs::write(&outside, b"\x89PNG\r\n").expect("outside image");
        let backend =
            AppBackend::with_paths(None, Some(vault.clone()), Some(tmp.path().join("docs")));
        assert!(backend.active_vault_path().is_some());
        let scope = handle.asset_protocol_scope();
        assert!(!scope.is_allowed(&image));

        allow_startup_asset_scopes(
            &handle,
            &backend,
            &gym_photo_cache::GymPhotoCacheRuntime::new(None),
            &link_preview::LinkPreviewCacheRuntime::new(None),
        );

        assert!(scope.is_allowed(&image), "the notebook's image loads");
        assert!(
            !scope.is_allowed(&outside),
            "nothing outside the notebook does"
        );
    }

    /// A secret given to an agent is plaintext on the disk: closing the app wipes it at once,
    /// however much of its time is left.
    #[test]
    fn run_event_exit_cleanup_wipes_active_secret_drop_files() {
        // A value of this test alone: the process's log redaction masks it while it lives, in the
        // lines of the tests running beside this one too.
        const SECRET: &str = "Zażółć gęślą jaźń — sekret na wyjście";
        let app = app_before_setup();
        let handle = app.handle().clone();
        let tmp = tempfile::tempdir().expect("tempdir");
        let base = tmp.path().join("secret-drops");
        let backend = AppBackend::with_paths(None, None, Some(tmp.path().join("docs")));
        let mut timeline = startup::StartupTimeline::new();
        let runtimes = SetupRuntimes {
            acp: acp_agents::AcpAgentsRuntime::with_paths(None, Some(base.clone()), None),
            ..setup_runtimes()
        };
        manage_runtime_state(&handle, backend, runtimes, None, &mut timeline);
        handle.manage(remote_threads::RemoteTerminalRuntime::new());

        let create = |owner: &str| {
            tauri::async_runtime::block_on(acp_agents::secret_drop_create(
                handle.clone(),
                owner.to_owned(),
                "Hasło do źródła".to_owned(),
                SECRET.to_owned(),
                Some(900),
            ))
        };
        let files: Vec<std::path::PathBuf> = ["sesja-ą", "sesja-ź"]
            .iter()
            .map(|owner| create(owner).expect("secret drop created").file_path.into())
            .collect();
        for file in &files {
            assert_eq!(
                std::fs::read_to_string(file).expect("the secret is on the disk"),
                SECRET
            );
        }

        cleanup_on_exit(&handle);

        for file in &files {
            assert!(
                !file.exists(),
                "RunEvent::Exit cleanup must wipe {} before its time is up",
                file.display()
            );
        }
        let left: Vec<_> = std::fs::read_dir(&base)
            .expect("the base folder stays")
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert!(left.is_empty(), "no run folder or lock stays: {left:?}");
        assert!(
            create("sesja-późna").is_err(),
            "a command still running while the app ends must not write a secret nobody will wipe"
        );
        assert!(
            std::fs::read_dir(&base)
                .expect("the base folder stays")
                .next()
                .is_none()
        );
    }

    #[cfg(unix)]
    #[test]
    fn run_event_exit_cleanup_stops_local_llama_runtime() {
        if std::process::Command::new("python3")
            .arg("--version")
            .status()
            .is_err()
        {
            return;
        }
        let app = app_before_setup();
        let handle = app.handle().clone();
        let docs = tempfile::tempdir().expect("tempdir");
        let backend = AppBackend::with_paths(None, None, Some(docs.path().join("docs")));
        let mut timeline = startup::StartupTimeline::new();
        for phase in ["config", "runtimes", "backend"] {
            timeline.mark(phase);
        }
        manage_runtime_state(&handle, backend, setup_runtimes(), None, &mut timeline);
        handle.manage(remote_threads::RemoteTerminalRuntime::new());
        handle.manage(local_ai::LocalLlamaRuntime::default());

        let mock = local_ai::tests::setup_mock_llama_server("exit-cleanup");
        std::fs::write(&mock.ready_file, b"ready\n").unwrap();
        let runtime = handle.state::<local_ai::LocalLlamaRuntime>();
        let bin_str = mock.bin_path.to_string_lossy().into_owned();
        tauri::async_runtime::block_on(runtime.ensure_chat_server(
            "qwen-exit",
            &mock.model_path,
            None,
            None,
            4096,
            2,
            Some(&bin_str),
            None,
        ))
        .expect("server starts");

        let pid: u32 = std::fs::read_to_string(&mock.spawn_log)
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(local_ai::tests::is_pid_alive(pid));

        cleanup_on_exit(&handle);

        assert!(
            runtime.running_chat_model_id().is_none(),
            "RunEvent::Exit cleanup must stop running local AI server"
        );
        assert!(
            !local_ai::tests::is_pid_alive(pid),
            "RunEvent::Exit cleanup must terminate llama-server so no orphan survives"
        );
    }

    #[test]
    fn run_event_exit_cleanup_closes_log_session_idempotently_and_prevents_false_crash_warning() {
        let t0: i64 = 1_700_000_000_000;
        let opts = || brulion_log::LoggerOptions {
            capacity: 100,
            session_info: "Brulion restart test".to_owned(),
            pid: 1234,
            zone: jiff::tz::TimeZone::UTC,
            ..brulion_log::LoggerOptions::default()
        };

        // 1. Clean exit via `cleanup_on_exit` called twice writes `=== session end ===` once.
        let clean_tmp = tempfile::tempdir().expect("clean tempdir");
        let clean_dir = clean_tmp.path().join("logs");
        let clean_app = app_before_setup();
        let clean_handle = clean_app.handle().clone();
        clean_handle.manage(remote_threads::RemoteTerminalRuntime::new());
        let diag = diagnostics::DiagnosticsRuntime::for_test_log_dir(clean_dir.clone(), t0);
        diag.record_for_test(
            "brulion.app",
            brulion_log::Level::Info,
            "zamykanie sesji: zażółć gęślą jaźń ąćęłńóśźż",
            t0 + 100,
        );
        clean_handle.manage(diag);

        cleanup_on_exit(&clean_handle);
        cleanup_on_exit(&clean_handle);

        let clean_text =
            std::fs::read_to_string(clean_dir.join("brulion.log")).expect("clean brulion.log");
        assert!(
            clean_text.contains("zamykanie sesji: zażółć gęślą jaźń ąćęłńóśźż"),
            "{clean_text}"
        );
        assert_eq!(
            clean_text.matches("=== session end ===").count(),
            1,
            "cleanup_on_exit must close the log session exactly once:\n{clean_text}"
        );

        let next_clean = brulion_log::Logger::new(
            opts(),
            Some(diagnostics::OsLogFiles::new(clean_dir)),
            t0 + 5_000,
        );
        assert!(next_clean.has_earlier_entries());
        let clean_msgs: Vec<String> = next_clean
            .entries(0)
            .into_iter()
            .map(|e| e.message)
            .collect();
        assert!(
            clean_msgs
                .iter()
                .all(|m| !m.contains("ended without closing") && !m.contains("Previous session")),
            "clean restart must not report unclosed previous session: {clean_msgs:?}"
        );

        // 2. Crash exit (no `cleanup_on_exit`) still accurately reports unclosed session.
        let crash_tmp = tempfile::tempdir().expect("crash tempdir");
        let crash_dir = crash_tmp.path().join("logs");
        {
            let crash_diag =
                diagnostics::DiagnosticsRuntime::for_test_log_dir(crash_dir.clone(), t0);
            crash_diag.record_for_test(
                "brulion.app",
                brulion_log::Level::Info,
                "praca przed awarią: żółw",
                t0 + 100,
            );
        }
        let next_crash = brulion_log::Logger::new(
            opts(),
            Some(diagnostics::OsLogFiles::new(crash_dir)),
            t0 + 5_000,
        );
        assert!(next_crash.has_earlier_entries());
        let crash_msgs: Vec<String> = next_crash
            .entries(0)
            .into_iter()
            .map(|e| e.message)
            .collect();
        assert!(
            crash_msgs
                .iter()
                .any(|m| m.contains("ended without closing")),
            "unclean restart must report unclosed previous session: {crash_msgs:?}"
        );
    }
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
        assert_eq!(c["bundle"]["macOS"]["minimumSystemVersion"], "13.3");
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

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum RustToken {
        Ident(String),
        Str(String),
        Punct(char),
        /// Non-string literals (numbers, chars, byte/C strings) kept as placeholders so argument
        /// counts stay accurate in calls like `app.emit("event", 0)`.
        Other,
    }

    fn is_ident_start(c: char) -> bool {
        c == '_' || c.is_alphabetic()
    }

    fn is_ident_continue(c: char) -> bool {
        c == '_' || c.is_alphanumeric()
    }

    fn parse_raw_string(chars: &[char], start: usize) -> Option<(String, usize)> {
        let mut i = start;
        let mut hashes = 0usize;
        while i < chars.len() && chars[i] == '#' {
            hashes += 1;
            i += 1;
        }
        if i >= chars.len() || chars[i] != '"' {
            return None;
        }
        i += 1;
        let content_start = i;
        while i < chars.len() {
            if chars[i] == '"' {
                let mut h = 0usize;
                while h < hashes && i + 1 + h < chars.len() && chars[i + 1 + h] == '#' {
                    h += 1;
                }
                if h == hashes {
                    let s: String = chars[content_start..i].iter().collect();
                    return Some((s, i + 1 + hashes));
                }
            }
            i += 1;
        }
        None
    }

    fn parse_quoted_string(chars: &[char], quote_idx: usize) -> (String, usize) {
        let mut i = quote_idx + 1;
        let mut out = String::new();
        while i < chars.len() {
            let c = chars[i];
            if c == '"' {
                return (out, i + 1);
            }
            if c == '\\' {
                i += 1;
                if i >= chars.len() {
                    break;
                }
                match chars[i] {
                    'n' => {
                        out.push('\n');
                        i += 1;
                    }
                    'r' => {
                        out.push('\r');
                        i += 1;
                    }
                    't' => {
                        out.push('\t');
                        i += 1;
                    }
                    '0' => {
                        out.push('\0');
                        i += 1;
                    }
                    '\\' => {
                        out.push('\\');
                        i += 1;
                    }
                    '"' => {
                        out.push('"');
                        i += 1;
                    }
                    '\'' => {
                        out.push('\'');
                        i += 1;
                    }
                    '\n' | '\r' => {
                        while i < chars.len() && chars[i].is_whitespace() {
                            i += 1;
                        }
                    }
                    'x' if i + 2 < chars.len() => {
                        let hex: String = chars[i + 1..i + 3].iter().collect();
                        if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                            out.push(byte as char);
                        }
                        i += 3;
                    }
                    'u' if i + 1 < chars.len() && chars[i + 1] == '{' => {
                        let mut end = i + 2;
                        while end < chars.len() && chars[end] != '}' {
                            end += 1;
                        }
                        let hex: String =
                            chars[i + 2..end].iter().filter(|&&ch| ch != '_').collect();
                        if let Ok(code) = u32::from_str_radix(&hex, 16)
                            && let Some(decoded) = char::from_u32(code)
                        {
                            out.push(decoded);
                        }
                        i = (end + 1).min(chars.len());
                    }
                    other => {
                        out.push(other);
                        i += 1;
                    }
                }
            } else {
                out.push(c);
                i += 1;
            }
        }
        (out, i)
    }

    fn skip_char_literal(chars: &[char], quote_idx: usize) -> Option<usize> {
        let next = *chars.get(quote_idx + 1)?;
        if next == '\\' {
            let mut i = quote_idx + 2;
            if i < chars.len() {
                i += 1;
            }
            while i < chars.len() && chars[i] != '\'' {
                i += 1;
            }
            return (i < chars.len()).then_some(i + 1);
        }
        if chars.get(quote_idx + 2) == Some(&'\'') {
            return Some(quote_idx + 3);
        }
        None
    }

    fn tokenize_rust(src: &str) -> Vec<RustToken> {
        let chars: Vec<char> = src.chars().collect();
        let mut tokens = Vec::new();
        let mut i = 0usize;
        while i < chars.len() {
            let c = chars[i];
            if c.is_whitespace() {
                i += 1;
                continue;
            }
            // Line comment.
            if c == '/' && chars.get(i + 1) == Some(&'/') {
                i += 2;
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            // Nested block comment.
            if c == '/' && chars.get(i + 1) == Some(&'*') {
                let mut depth = 1usize;
                i += 2;
                while i < chars.len() && depth > 0 {
                    if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                        depth += 1;
                        i += 2;
                    } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                continue;
            }
            // Byte/C raw string literals: br"...", br#"..."#, cr"...", cr#"..."#.
            if matches!(c, 'b' | 'c')
                && chars.get(i + 1) == Some(&'r')
                && let Some((_, end)) = parse_raw_string(&chars, i + 2)
            {
                tokens.push(RustToken::Other);
                i = end;
                continue;
            }
            // Byte/C string literals: b"...", c"...".
            if matches!(c, 'b' | 'c') && chars.get(i + 1) == Some(&'"') {
                let (_, end) = parse_quoted_string(&chars, i + 1);
                tokens.push(RustToken::Other);
                i = end;
                continue;
            }
            // Byte character literal: b'x', b'\''...
            if c == 'b'
                && chars.get(i + 1) == Some(&'\'')
                && let Some(end) = skip_char_literal(&chars, i + 1)
            {
                tokens.push(RustToken::Other);
                i = end;
                continue;
            }
            // Raw string literal: r"...", r#"..."#.
            if c == 'r'
                && let Some((s, end)) = parse_raw_string(&chars, i + 1)
            {
                tokens.push(RustToken::Str(s));
                i = end;
                continue;
            }
            // Raw identifier: r#ident.
            if c == 'r'
                && chars.get(i + 1) == Some(&'#')
                && chars.get(i + 2).is_some_and(|&ch| is_ident_start(ch))
            {
                let start = i + 2;
                i = start + 1;
                while i < chars.len() && is_ident_continue(chars[i]) {
                    i += 1;
                }
                tokens.push(RustToken::Ident(chars[start..i].iter().collect()));
                continue;
            }
            // Normal string literal.
            if c == '"' {
                let (s, end) = parse_quoted_string(&chars, i);
                tokens.push(RustToken::Str(s));
                i = end;
                continue;
            }
            // Character literal vs lifetime.
            if c == '\'' {
                if let Some(end) = skip_char_literal(&chars, i) {
                    tokens.push(RustToken::Other);
                    i = end;
                    continue;
                }
                tokens.push(RustToken::Punct('\''));
                i += 1;
                continue;
            }
            // Numeric literal (kept out of Ident so suffixes like `0u8` do not mimic identifiers).
            if c.is_ascii_digit() {
                i += 1;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                tokens.push(RustToken::Other);
                continue;
            }
            // Identifier.
            if is_ident_start(c) {
                let start = i;
                i += 1;
                while i < chars.len() && is_ident_continue(chars[i]) {
                    i += 1;
                }
                tokens.push(RustToken::Ident(chars[start..i].iter().collect()));
                continue;
            }
            tokens.push(RustToken::Punct(c));
            i += 1;
        }
        tokens
    }

    fn closing_delim(open: char) -> Option<char> {
        match open {
            '(' => Some(')'),
            '[' => Some(']'),
            '{' => Some('}'),
            _ => None,
        }
    }

    /// Returns the index right after the matching closing delimiter for `tokens[open_idx]`.
    fn find_matching_delim(tokens: &[RustToken], open_idx: usize) -> Option<usize> {
        let RustToken::Punct(open) = tokens.get(open_idx)? else {
            return None;
        };
        let close = closing_delim(*open)?;
        let mut depth = 0usize;
        for (idx, tok) in tokens.iter().enumerate().skip(open_idx) {
            match tok {
                RustToken::Punct(ch) if *ch == *open => depth += 1,
                RustToken::Punct(ch) if *ch == close => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(idx + 1);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Splits a token slice on top-level commas (outside `()`, `[]`, `{}`).
    fn split_top_level_commas(tokens: &[RustToken]) -> Vec<&[RustToken]> {
        let mut parts = Vec::new();
        let mut start = 0usize;
        let mut paren = 0usize;
        let mut bracket = 0usize;
        let mut brace = 0usize;
        for (idx, tok) in tokens.iter().enumerate() {
            match tok {
                RustToken::Punct('(') => paren += 1,
                RustToken::Punct(')') => paren = paren.saturating_sub(1),
                RustToken::Punct('[') => bracket += 1,
                RustToken::Punct(']') => bracket = bracket.saturating_sub(1),
                RustToken::Punct('{') => brace += 1,
                RustToken::Punct('}') => brace = brace.saturating_sub(1),
                RustToken::Punct(',') if paren == 0 && bracket == 0 && brace == 0 => {
                    parts.push(&tokens[start..idx]);
                    start = idx + 1;
                }
                _ => {}
            }
        }
        if start < tokens.len() {
            parts.push(&tokens[start..]);
        }
        parts
    }

    /// True if a `cfg(...)` inner predicate is strictly test-only (`test` or `all(..., test, ...)`),
    /// returning false for `any(..., test)` and `not(test)`.
    fn is_test_only_cfg_predicate(pred: &[RustToken]) -> bool {
        if matches!(pred, [RustToken::Ident(id)] if id == "test") {
            return true;
        }
        if matches!(pred.first(), Some(RustToken::Ident(id)) if id == "all")
            && matches!(pred.get(1), Some(RustToken::Punct('(')))
            && find_matching_delim(pred, 1) == Some(pred.len())
        {
            return split_top_level_commas(&pred[2..pred.len() - 1])
                .into_iter()
                .any(is_test_only_cfg_predicate);
        }
        false
    }

    fn is_cfg_test_attr_inner(inner: &[RustToken]) -> bool {
        matches!(inner.first(), Some(RustToken::Ident(id)) if id == "cfg")
            && matches!(inner.get(1), Some(RustToken::Punct('(')))
            && find_matching_delim(inner, 1) == Some(inner.len())
            && is_test_only_cfg_predicate(&inner[2..inner.len() - 1])
    }

    fn skip_single_item(tokens: &[RustToken], mut i: usize) -> usize {
        // Consume any additional outer attributes on the same item.
        while i + 1 < tokens.len()
            && tokens[i] == RustToken::Punct('#')
            && tokens[i + 1] == RustToken::Punct('[')
            && let Some(end) = find_matching_delim(tokens, i + 1)
        {
            i = end;
        }
        // Skip visibility and qualifiers so we can distinguish `const NAME = ...;` from `const fn`.
        loop {
            match tokens.get(i) {
                Some(RustToken::Ident(id)) if id == "pub" => {
                    i += 1;
                    if tokens.get(i) == Some(&RustToken::Punct('('))
                        && let Some(end) = find_matching_delim(tokens, i)
                    {
                        i = end;
                    }
                }
                Some(RustToken::Ident(id))
                    if matches!(id.as_str(), "default" | "async" | "unsafe" | "extern") =>
                {
                    i += 1;
                    if id == "extern" && matches!(tokens.get(i), Some(RustToken::Str(_))) {
                        i += 1;
                    }
                }
                _ => break,
            }
        }
        let semicolon_only = match tokens.get(i) {
            Some(RustToken::Ident(id)) if matches!(id.as_str(), "use" | "type" | "static") => true,
            Some(RustToken::Ident(id)) if id == "const" => {
                !matches!(tokens.get(i + 1), Some(RustToken::Ident(next)) if next == "fn")
            }
            _ => false,
        };
        let mut paren = 0usize;
        let mut bracket = 0usize;
        let mut brace = 0usize;
        while i < tokens.len() {
            match tokens[i] {
                RustToken::Punct('(') => paren += 1,
                RustToken::Punct(')') => paren = paren.saturating_sub(1),
                RustToken::Punct('[') => bracket += 1,
                RustToken::Punct(']') => bracket = bracket.saturating_sub(1),
                RustToken::Punct('{') if !semicolon_only && paren == 0 && bracket == 0 => {
                    return find_matching_delim(tokens, i).unwrap_or(tokens.len());
                }
                RustToken::Punct('{') => brace += 1,
                RustToken::Punct('}') => brace = brace.saturating_sub(1),
                RustToken::Punct(';') if paren == 0 && bracket == 0 && brace == 0 => {
                    return i + 1;
                }
                _ => {}
            }
            i += 1;
        }
        tokens.len()
    }

    /// Removes `#[cfg(test)]` (and `#[cfg(all(test, ...))]`) items while keeping production code
    /// and `#[cfg(any(..., test))]` items intact.
    fn strip_cfg_test_items(tokens: &[RustToken]) -> Vec<RustToken> {
        let mut out = Vec::with_capacity(tokens.len());
        let mut i = 0usize;
        while i < tokens.len() {
            if tokens[i] == RustToken::Punct('#') {
                // Inner attribute `#![cfg(test)]` marks the whole module test-only.
                if tokens.get(i + 1) == Some(&RustToken::Punct('!'))
                    && tokens.get(i + 2) == Some(&RustToken::Punct('['))
                    && let Some(end) = find_matching_delim(tokens, i + 2)
                    && is_cfg_test_attr_inner(&tokens[i + 3..end - 1])
                {
                    return Vec::new();
                }
                if tokens.get(i + 1) == Some(&RustToken::Punct('['))
                    && let Some(end) = find_matching_delim(tokens, i + 1)
                    && is_cfg_test_attr_inner(&tokens[i + 2..end - 1])
                {
                    i = skip_single_item(tokens, end);
                    continue;
                }
            }
            out.push(tokens[i].clone());
            i += 1;
        }
        out
    }

    fn parse_rust_path(tokens: &[RustToken]) -> Option<Vec<String>> {
        let mut i = 0usize;
        if tokens.len() >= 2
            && tokens[0] == RustToken::Punct(':')
            && tokens[1] == RustToken::Punct(':')
        {
            i = 2;
        }
        let mut segments = Vec::new();
        loop {
            let RustToken::Ident(seg) = tokens.get(i)? else {
                return None;
            };
            segments.push(seg.clone());
            i += 1;
            if i == tokens.len() {
                return Some(segments);
            }
            if tokens.get(i) == Some(&RustToken::Punct(':'))
                && tokens.get(i + 1) == Some(&RustToken::Punct(':'))
            {
                i += 2;
            } else {
                return None;
            }
        }
    }

    /// Extracts every Tauri command registered in any `generate_handler![...]` invocation in
    /// production code (including `#[cfg(...)]`-gated entries).
    fn extract_registered_commands(src: &str) -> Result<Vec<String>, String> {
        let tokens = strip_cfg_test_items(&tokenize_rust(src));
        let mut commands = Vec::new();
        let mut handler_blocks = 0usize;
        let mut i = 0usize;
        while i + 2 < tokens.len() {
            if matches!(&tokens[i], RustToken::Ident(id) if id == "generate_handler")
                && tokens[i + 1] == RustToken::Punct('!')
                && matches!(
                    tokens[i + 2],
                    RustToken::Punct('[') | RustToken::Punct('(') | RustToken::Punct('{')
                )
            {
                let end = find_matching_delim(&tokens, i + 2)
                    .ok_or_else(|| "unterminated generate_handler! invocation".to_owned())?;
                handler_blocks += 1;
                for entry in split_top_level_commas(&tokens[i + 3..end - 1]) {
                    let mut pos = 0usize;
                    while pos + 1 < entry.len()
                        && entry[pos] == RustToken::Punct('#')
                        && entry[pos + 1] == RustToken::Punct('[')
                    {
                        pos = find_matching_delim(entry, pos + 1).ok_or_else(|| {
                            "unterminated attribute inside generate_handler!".to_owned()
                        })?;
                    }
                    let rest = &entry[pos..];
                    if rest.is_empty() {
                        continue;
                    }
                    let path = parse_rust_path(rest).ok_or_else(|| {
                        format!("unexpected entry inside generate_handler!: {rest:?}")
                    })?;
                    let cmd = path
                        .last()
                        .ok_or_else(|| "empty command path in generate_handler!".to_owned())?;
                    commands.push(cmd.clone());
                }
                i = end;
                continue;
            }
            i += 1;
        }
        if handler_blocks == 0 {
            return Err("no tauri::generate_handler![...] invocation found".to_owned());
        }
        Ok(commands)
    }

    fn module_path_for_file(src_root: &std::path::Path, file: &std::path::Path) -> String {
        let rel = file.strip_prefix(src_root).unwrap_or(file);
        let mut parts: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        if let Some(last) = parts.last_mut()
            && let Some(stem) = last.strip_suffix(".rs")
        {
            *last = stem.to_owned();
        }
        if matches!(
            parts.last().map(String::as_str),
            Some("lib" | "main" | "mod")
        ) {
            parts.pop();
        }
        parts.join("::")
    }

    fn normalize_mod_and_item(current_mod: &str, segments: &[String]) -> Option<(String, String)> {
        if segments.is_empty() {
            return None;
        }
        let mut resolved: Vec<String> = match segments[0].as_str() {
            "crate" => Vec::new(),
            "self" => {
                if current_mod.is_empty() {
                    Vec::new()
                } else {
                    current_mod.split("::").map(str::to_owned).collect()
                }
            }
            "super" => {
                let mut base: Vec<String> = if current_mod.is_empty() {
                    Vec::new()
                } else {
                    current_mod.split("::").map(str::to_owned).collect()
                };
                base.pop();
                base
            }
            _ => Vec::new(),
        };
        let start = if matches!(segments[0].as_str(), "crate" | "self" | "super") {
            1
        } else {
            0
        };
        for seg in &segments[start..] {
            if seg == "super" {
                resolved.pop();
            } else if seg != "self" {
                resolved.push(seg.clone());
            }
        }
        let item = resolved.pop()?;
        Some((resolved.join("::"), item))
    }

    fn collect_use_tree(
        current_mod: &str,
        prefix: &[String],
        tree: &[RustToken],
        out: &mut std::collections::BTreeMap<String, (String, String)>,
    ) {
        let mut i = 0usize;
        if tree.len() >= 2 && tree[0] == RustToken::Punct(':') && tree[1] == RustToken::Punct(':') {
            i = 2;
        }
        let mut segs = prefix.to_vec();
        while i < tree.len() {
            match &tree[i] {
                RustToken::Ident(id) if id == "as" => {
                    if let Some(RustToken::Ident(alias)) = tree.get(i + 1)
                        && alias != "_"
                        && let Some(target) = normalize_mod_and_item(current_mod, &segs)
                    {
                        out.insert(alias.clone(), target);
                    }
                    return;
                }
                RustToken::Ident(id) => {
                    segs.push(id.clone());
                    i += 1;
                    if tree.get(i) == Some(&RustToken::Punct(':'))
                        && tree.get(i + 1) == Some(&RustToken::Punct(':'))
                    {
                        i += 2;
                    }
                }
                RustToken::Punct('{') => {
                    if let Some(end) = find_matching_delim(tree, i) {
                        for sub in split_top_level_commas(&tree[i + 1..end - 1]) {
                            if !sub.is_empty() {
                                collect_use_tree(current_mod, &segs, sub, out);
                            }
                        }
                    }
                    return;
                }
                RustToken::Punct('*') => return,
                _ => return,
            }
        }
        if let Some(last) = segs.last()
            && last != "self"
            && let Some(target) = normalize_mod_and_item(current_mod, &segs)
        {
            out.insert(target.1.clone(), target);
        }
    }

    fn extract_use_imports(
        current_mod: &str,
        tokens: &[RustToken],
    ) -> std::collections::BTreeMap<String, (String, String)> {
        let mut imports = std::collections::BTreeMap::new();
        let mut i = 0usize;
        while i < tokens.len() {
            if matches!(&tokens[i], RustToken::Ident(id) if id == "use") {
                let mut end = i + 1;
                let mut depth = 0usize;
                while end < tokens.len() {
                    match tokens[end] {
                        RustToken::Punct('{') => depth += 1,
                        RustToken::Punct('}') => depth = depth.saturating_sub(1),
                        RustToken::Punct(';') if depth == 0 => break,
                        _ => {}
                    }
                    end += 1;
                }
                if end < tokens.len() {
                    collect_use_tree(current_mod, &[], &tokens[i + 1..end], &mut imports);
                    i = end + 1;
                    continue;
                }
            }
            i += 1;
        }
        imports
    }

    fn is_event_const_name(name: &str) -> bool {
        name == "EVENT" || name.starts_with("EVENT_") || name.ends_with("_EVENT")
    }

    /// Scans `const NAME: &['static] str = "literal" | PATH;` declarations.
    fn extract_str_consts(
        tokens: &[RustToken],
    ) -> (
        std::collections::BTreeMap<String, String>,
        std::collections::BTreeMap<String, Vec<String>>,
    ) {
        let mut literals = std::collections::BTreeMap::new();
        let mut aliases = std::collections::BTreeMap::new();
        let mut i = 0usize;
        while i < tokens.len() {
            if matches!(&tokens[i], RustToken::Ident(id) if id == "const")
                && let Some(RustToken::Ident(name)) = tokens.get(i + 1)
                && tokens.get(i + 2) == Some(&RustToken::Punct(':'))
                && tokens.get(i + 3) == Some(&RustToken::Punct('&'))
            {
                let mut pos = i + 4;
                if tokens.get(pos) == Some(&RustToken::Punct('\''))
                    && matches!(tokens.get(pos + 1), Some(RustToken::Ident(lt)) if lt == "static")
                {
                    pos += 2;
                }
                if matches!(tokens.get(pos), Some(RustToken::Ident(ty)) if ty == "str")
                    && tokens.get(pos + 1) == Some(&RustToken::Punct('='))
                {
                    let val_start = pos + 2;
                    let mut semi = val_start;
                    while semi < tokens.len() && tokens[semi] != RustToken::Punct(';') {
                        semi += 1;
                    }
                    if semi < tokens.len() {
                        let rhs = &tokens[val_start..semi];
                        if let [RustToken::Str(val)] = rhs {
                            literals.insert(name.clone(), val.clone());
                        } else if let Some(path) = parse_rust_path(rhs) {
                            aliases.insert(name.clone(), path);
                        }
                        i = semi + 1;
                        continue;
                    }
                }
            }
            i += 1;
        }
        (literals, aliases)
    }

    fn tauri_emit_spec(method: &str) -> Option<(usize, usize)> {
        match method {
            "emit" | "emit_str" => Some((2, 0)),
            "emit_to" | "emit_str_to" => Some((3, 1)),
            "emit_filter" | "emit_str_filter" => Some((3, 0)),
            _ => None,
        }
    }

    fn skip_optional_turbofish(tokens: &[RustToken], mut pos: usize) -> usize {
        if tokens.get(pos) == Some(&RustToken::Punct(':'))
            && tokens.get(pos + 1) == Some(&RustToken::Punct(':'))
            && tokens.get(pos + 2) == Some(&RustToken::Punct('<'))
        {
            pos += 3;
            let mut depth = 1usize;
            while pos < tokens.len() && depth > 0 {
                match tokens[pos] {
                    RustToken::Punct('<') => depth += 1,
                    RustToken::Punct('>') => depth -= 1,
                    _ => {}
                }
                pos += 1;
            }
        }
        pos
    }

    struct SourceModule {
        label: String,
        mod_path: String,
        tokens: Vec<RustToken>,
    }

    fn resolve_const_path(
        current_mod: &str,
        imports: &std::collections::BTreeMap<String, (String, String)>,
        consts: &std::collections::BTreeMap<(String, String), String>,
        segments: &[String],
    ) -> Option<String> {
        if segments.len() == 1 {
            let name = &segments[0];
            if let Some(val) = consts.get(&(current_mod.to_owned(), name.clone())) {
                return Some(val.clone());
            }
            if let Some((target_mod, target_name)) = imports.get(name)
                && let Some(val) = consts.get(&(target_mod.clone(), target_name.clone()))
            {
                return Some(val.clone());
            }
            // Fallback for glob imports: accept only if unique across all modules.
            let mut matches = consts
                .iter()
                .filter(|((_, cname), _)| cname == name)
                .map(|(_, val)| val);
            let first = matches.next()?;
            if matches.next().is_none() {
                return Some(first.clone());
            }
            return None;
        }
        if let Some(key) = normalize_mod_and_item(current_mod, segments)
            && let Some(val) = consts.get(&key)
        {
            return Some(val.clone());
        }
        // Handle imported module alias like `use crate::foo as bar; bar::MY_EVENT`.
        if segments.len() == 2
            && let Some((target_parent, target_mod)) = imports.get(&segments[0])
        {
            let full_mod = if target_parent.is_empty() {
                target_mod.clone()
            } else {
                format!("{target_parent}::{target_mod}")
            };
            if let Some(val) = consts.get(&(full_mod, segments[1].clone())) {
                return Some(val.clone());
            }
        }
        None
    }

    /// Extracts every Tauri event name defined as an `EVENT` / `EVENT_*` / `*_EVENT` `&str`
    /// constant or emitted via `.emit*` / `Emitter::emit*` across the supplied Rust modules.
    fn extract_tauri_events_from_modules(
        modules: &[SourceModule],
    ) -> Result<std::collections::BTreeSet<String>, String> {
        let mut consts: std::collections::BTreeMap<(String, String), String> =
            std::collections::BTreeMap::new();
        let mut aliases: Vec<(String, String, Vec<String>)> = Vec::new();
        let mut imports_by_mod: std::collections::BTreeMap<
            String,
            std::collections::BTreeMap<String, (String, String)>,
        > = std::collections::BTreeMap::new();
        let mut event_const_keys: Vec<(String, String)> = Vec::new();

        for m in modules {
            let imports = extract_use_imports(&m.mod_path, &m.tokens);
            imports_by_mod.insert(m.mod_path.clone(), imports);
            let (lits, mod_aliases) = extract_str_consts(&m.tokens);
            for (name, val) in lits {
                if is_event_const_name(&name) {
                    event_const_keys.push((m.mod_path.clone(), name.clone()));
                }
                consts.insert((m.mod_path.clone(), name), val);
            }
            for (name, target) in mod_aliases {
                if is_event_const_name(&name) {
                    event_const_keys.push((m.mod_path.clone(), name.clone()));
                }
                aliases.push((m.mod_path.clone(), name, target));
            }
        }

        // Resolve const-to-const aliases (e.g., `const MY_EVENT: &str = crate::rpc::SHELL_EVENT;`).
        for _ in 0..8 {
            let mut progressed = false;
            for (mod_path, name, target) in &aliases {
                let key = (mod_path.clone(), name.clone());
                if consts.contains_key(&key) {
                    continue;
                }
                let empty = std::collections::BTreeMap::new();
                let imports = imports_by_mod.get(mod_path).unwrap_or(&empty);
                if let Some(val) = resolve_const_path(mod_path, imports, &consts, target) {
                    consts.insert(key, val);
                    progressed = true;
                }
            }
            if !progressed {
                break;
            }
        }

        let mut events = std::collections::BTreeSet::new();
        for key in &event_const_keys {
            if let Some(val) = consts.get(key) {
                events.insert(val.clone());
            }
        }

        // Inspect every Tauri `Emitter` call site (`.emit`, `.emit_to`, `.emit_str`, `.emit_str_to`,
        // `.emit_filter`, `.emit_str_filter`, plus UFCS `Emitter::emit*`).
        for m in modules {
            let empty = std::collections::BTreeMap::new();
            let imports = imports_by_mod.get(&m.mod_path).unwrap_or(&empty);
            let toks = &m.tokens;
            let mut i = 0usize;
            while i < toks.len() {
                let call = if toks[i] == RustToken::Punct('.')
                    && let Some(RustToken::Ident(method)) = toks.get(i + 1)
                    && let Some((arity, event_arg_idx)) = tauri_emit_spec(method)
                {
                    let lparen = skip_optional_turbofish(toks, i + 2);
                    (toks.get(lparen) == Some(&RustToken::Punct('('))).then_some((
                        method.as_str(),
                        lparen,
                        arity,
                        event_arg_idx,
                    ))
                } else if matches!(&toks[i], RustToken::Ident(id) if id == "Emitter")
                    && toks.get(i + 1) == Some(&RustToken::Punct(':'))
                    && toks.get(i + 2) == Some(&RustToken::Punct(':'))
                    && let Some(RustToken::Ident(method)) = toks.get(i + 3)
                    && let Some((arity, event_arg_idx)) = tauri_emit_spec(method)
                {
                    let lparen = skip_optional_turbofish(toks, i + 4);
                    (toks.get(lparen) == Some(&RustToken::Punct('('))).then_some((
                        method.as_str(),
                        lparen,
                        arity + 1,
                        event_arg_idx + 1,
                    ))
                } else {
                    None
                };

                if let Some((method, lparen, expected_arity, event_arg_idx)) = call
                    && let Some(end) = find_matching_delim(toks, lparen)
                {
                    let mut args = split_top_level_commas(&toks[lparen + 1..end - 1]);
                    if args.last().is_some_and(|a| a.is_empty()) {
                        args.pop();
                    }
                    if args.len() == expected_arity {
                        let mut event_expr = args[event_arg_idx];
                        while event_expr.first() == Some(&RustToken::Punct('&')) {
                            event_expr = &event_expr[1..];
                        }
                        match event_expr {
                            [RustToken::Str(lit)] => {
                                events.insert(lit.clone());
                            }
                            _ => {
                                let resolved = parse_rust_path(event_expr).and_then(|segs| {
                                    resolve_const_path(&m.mod_path, imports, &consts, &segs)
                                });
                                let Some(event_name) = resolved else {
                                    return Err(format!(
                                        "unresolvable Tauri `{method}` event argument in {}: {event_expr:?}",
                                        m.label
                                    ));
                                };
                                events.insert(event_name);
                            }
                        }
                    }
                }
                i += 1;
            }
        }
        Ok(events)
    }

    fn collect_tauri_events_in_src() -> std::collections::BTreeSet<String> {
        let src_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files: Vec<std::path::PathBuf> = walkdir::WalkDir::new(&src_root)
            .into_iter()
            .map(|entry| entry.expect("walk src-tauri/src"))
            .filter(|entry| {
                entry.file_type().is_file()
                    && entry.path().extension().and_then(|e| e.to_str()) == Some("rs")
            })
            .map(|entry| entry.into_path())
            .collect();
        files.sort();
        assert!(
            !files.is_empty(),
            "expected Rust sources under src-tauri/src"
        );

        let modules: Vec<SourceModule> = files
            .iter()
            .map(|path| {
                let raw = std::fs::read_to_string(path)
                    .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
                let rel = path
                    .strip_prefix(&src_root)
                    .unwrap_or(path)
                    .display()
                    .to_string();
                SourceModule {
                    label: format!("src-tauri/src/{rel}"),
                    mod_path: module_path_for_file(&src_root, path),
                    tokens: strip_cfg_test_items(&tokenize_rust(&raw)),
                }
            })
            .collect();

        extract_tauri_events_from_modules(&modules)
            .unwrap_or_else(|e| panic!("failed to extract Tauri events from src-tauri/src: {e}"))
    }

    fn markdown_section<'a>(
        doc: &'a str,
        heading: &str,
        stop_prefixes: &[&str],
    ) -> Result<&'a str, String> {
        let mut in_section = false;
        let mut start_offset = 0usize;
        let mut offset = 0usize;
        for line in doc.split_inclusive('\n') {
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if !in_section {
                if trimmed == heading {
                    in_section = true;
                    start_offset = offset + line.len();
                }
            } else if stop_prefixes
                .iter()
                .any(|prefix| trimmed.starts_with(prefix))
            {
                return Ok(&doc[start_offset..offset]);
            }
            offset += line.len();
        }
        if in_section {
            Ok(&doc[start_offset..])
        } else {
            Err(format!("docs/TAURI.md lacks section `{heading}`"))
        }
    }

    fn extract_documented_commands(doc: &str) -> Result<Vec<String>, String> {
        let section = markdown_section(doc, "## Native Shell Commands", &["## ", "### "])?;
        let mut cmds = Vec::new();
        for line in section.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("| `")
                && let Some((cmd, after)) = rest.split_once("` |")
                && !cmd.is_empty()
                && !after.is_empty()
            {
                cmds.push(cmd.to_owned());
            }
        }
        Ok(cmds)
    }

    fn extract_documented_events(doc: &str) -> Result<Vec<String>, String> {
        let section = markdown_section(doc, "### Shell Events", &["## ", "### "])?;
        let mut events = Vec::new();
        for line in section.lines() {
            let trimmed = line.trim_start();
            let rest = trimmed
                .strip_prefix("* `")
                .or_else(|| trimmed.strip_prefix("- `"));
            if let Some(rest) = rest
                && let Some((name, _)) = rest.split_once('`')
                && !name.is_empty()
            {
                events.push(name.to_owned());
            }
        }
        Ok(events)
    }

    fn verify_documented_contract(
        doc: &str,
        registered_commands: &[String],
        code_events: &std::collections::BTreeSet<String>,
        rpc_method_count: usize,
    ) -> Result<(), String> {
        let mut errors = Vec::new();

        let mut registered_set = std::collections::BTreeSet::new();
        for cmd in registered_commands {
            if !registered_set.insert(cmd.clone()) {
                errors.push(format!("duplicate command `{cmd}` in generate_handler!"));
            }
        }

        let documented_commands = extract_documented_commands(doc)?;
        let mut documented_cmd_set = std::collections::BTreeSet::new();
        for cmd in &documented_commands {
            if !documented_cmd_set.insert(cmd.clone()) {
                errors.push(format!(
                    "duplicate command `{cmd}` in docs/TAURI.md Native Shell Commands"
                ));
            }
        }

        let missing_cmds: Vec<&String> = registered_set.difference(&documented_cmd_set).collect();
        if !missing_cmds.is_empty() {
            errors.push(format!(
                "registered Tauri commands missing from docs/TAURI.md `## Native Shell Commands`: {missing_cmds:?}"
            ));
        }
        let stale_cmds: Vec<&String> = documented_cmd_set.difference(&registered_set).collect();
        if !stale_cmds.is_empty() {
            errors.push(format!(
                "commands documented in docs/TAURI.md `## Native Shell Commands` but not registered in generate_handler!: {stale_cmds:?}"
            ));
        }

        let documented_events = extract_documented_events(doc)?;
        let mut documented_event_set = std::collections::BTreeSet::new();
        for ev in &documented_events {
            if !documented_event_set.insert(ev.clone()) {
                errors.push(format!(
                    "duplicate event `{ev}` in docs/TAURI.md `### Shell Events`"
                ));
            }
        }

        let missing_events: Vec<&String> = code_events.difference(&documented_event_set).collect();
        if !missing_events.is_empty() {
            errors.push(format!(
                "emitted Tauri events missing from docs/TAURI.md `### Shell Events`: {missing_events:?}"
            ));
        }
        let stale_events: Vec<&String> = documented_event_set.difference(code_events).collect();
        if !stale_events.is_empty() {
            errors.push(format!(
                "events documented in docs/TAURI.md `### Shell Events` but not emitted in src-tauri/src: {stale_events:?}"
            ));
        }

        if !doc.contains(&format!("{rpc_method_count}-method")) {
            errors.push(format!(
                "docs/TAURI.md does not say the contract has {rpc_method_count} methods"
            ));
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("\n"))
        }
    }

    #[test]
    fn documented_events_and_commands_match_the_code() {
        let doc = include_str!("../../docs/TAURI.md");
        let registered_commands = extract_registered_commands(include_str!("lib.rs"))
            .expect("extract registered Tauri commands from src-tauri/src/lib.rs");
        assert!(
            !registered_commands.is_empty(),
            "expected registered Tauri commands in src-tauri/src/lib.rs"
        );
        let code_events = collect_tauri_events_in_src();
        assert!(
            !code_events.is_empty(),
            "expected emitted Tauri events in src-tauri/src"
        );

        if let Err(err) = verify_documented_contract(
            doc,
            &registered_commands,
            &code_events,
            crate::rpc::RPC_METHODS.len(),
        ) {
            panic!("{err}");
        }
    }

    /// A name that is no command (any more) would only look like a decision.
    #[test]
    fn the_commands_of_a_window_without_its_notebook_are_registered() {
        let registered = extract_registered_commands(include_str!("lib.rs"))
            .expect("extract registered Tauri commands from src-tauri/src/lib.rs");
        for command in crate::notebook_windows::COMMANDS_ABOUT_THE_APP {
            assert!(registered.iter().any(|r| r == command), "{command}");
        }
    }

    #[test]
    fn contract_extractors_handle_cfg_commands_all_emit_forms_and_doc_drift() {
        let sample_lib = r##"
            fn run() {
                let _ = tauri::generate_handler![
                    commands::rpc,
                    #[cfg(desktop)]
                    platform_desktop::desktop_only_cmd,
                    #[cfg(all(unix, not(target_os = "android")))]
                    unix_mod::sub::nested_cmd,
                    // commented::ignored_cmd,
                    /* multi-line /* nested */ block::ignored_cmd, */
                ];
                #[cfg(feature = "extra")]
                let _ = generate_handler!(extra::feature_cmd);
            }

            #[cfg(test)]
            mod tests {
                fn fake() {
                    let _ = tauri::generate_handler![tests::must_not_be_extracted];
                }
            }
        "##;
        let cmds = extract_registered_commands(sample_lib).expect("extract sample commands");
        assert_eq!(
            cmds,
            vec!["rpc", "desktop_only_cmd", "nested_cmd", "feature_cmd"]
        );

        let sample_modules = vec![
            SourceModule {
                label: "src-tauri/src/alpha.rs".to_owned(),
                mod_path: "alpha".to_owned(),
                tokens: strip_cfg_test_items(&tokenize_rust(
                    r##"
                    pub const EVENT_ALPHA: &str = "brulion://alpha";
                    const UNEMITTED_EVENT: &str = "brulion://const-only";
                    const NON_EVENT_LABEL: &str = "hello";
                    fn emit_stuff() {
                        let quote = '"';
                        let _raw = r#"app.emit("brulion://inside-raw-string", ())"#;
                        /* /* app.emit("brulion://inside-comment", ()); */ */
                        app.emit("brulion://literal-emit", 1);
                        app.emit("brulion://char-payload-emit", 'x');
                        window.emit_to("main", EVENT_ALPHA, 2,);
                        app.emit_filter::<&str>("brulion://filtered-emit", 3, |_| true);
                        tauri::Emitter::emit_str(&app, "brulion://ufcs-emit", "{}");
                    }
                    #[cfg(any(unix, test))]
                    fn unix_and_test_emit() {
                        app.emit("brulion://unix-any-test", ());
                    }
                    #[cfg(test)]
                    fn test_only_helper() {
                        app.emit("brulion://must-ignore-test-fn", ());
                    }
                    #[cfg(all(test, unix))]
                    mod tests {
                        const TEST_EVENT: &str = "brulion://must-ignore-test-mod";
                        fn t() {
                            app.emit(TEST_EVENT, ());
                        }
                    }
                    "##,
                )),
            },
            SourceModule {
                label: "src-tauri/src/beta.rs".to_owned(),
                mod_path: "beta".to_owned(),
                tokens: strip_cfg_test_items(&tokenize_rust(
                    r#"
                    use crate::alpha::EVENT_ALPHA as ALIASED_ALPHA;
                    pub const EVENT: &str = "brulion://beta-watch";
                    fn fire() {
                        app.emit(ALIASED_ALPHA, ());
                        app.emit(EVENT, ());
                        app.emit(crate::alpha::EVENT_ALPHA, ());
                    }
                    "#,
                )),
            },
        ];
        let events =
            extract_tauri_events_from_modules(&sample_modules).expect("extract sample events");
        let expected: std::collections::BTreeSet<String> = [
            "brulion://alpha",
            "brulion://const-only",
            "brulion://literal-emit",
            "brulion://char-payload-emit",
            "brulion://filtered-emit",
            "brulion://ufcs-emit",
            "brulion://unix-any-test",
            "brulion://beta-watch",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(events, expected);

        // Dynamic/unresolvable emit argument must fail loudly rather than silently passing.
        let unresolvable = vec![SourceModule {
            label: "src-tauri/src/bad.rs".to_owned(),
            mod_path: "bad".to_owned(),
            tokens: strip_cfg_test_items(&tokenize_rust(
                r#"fn bad(name: &str) { app.emit(name, ()); }"#,
            )),
        }];
        let err = extract_tauri_events_from_modules(&unresolvable)
            .expect_err("dynamic event name must fail extraction");
        assert!(err.contains("unresolvable"), "unexpected error: {err}");

        // Doc verification must fail when either a command or an event is missing or stale.
        let good_doc = "\
221-method contract

## Native Shell Commands

| Command | Args | Returns |
|---|---|---|
| `rpc` | – | ok |
| `desktop_only_cmd` | – | ok |
| `nested_cmd` | – | ok |
| `feature_cmd` | – | ok |

### Shell Events

* `brulion://alpha` — alpha.
* `brulion://beta-watch` — beta.
* `brulion://char-payload-emit` — char.
* `brulion://const-only` — const.
* `brulion://filtered-emit` — filtered.
* `brulion://literal-emit` — literal.
* `brulion://ufcs-emit` — ufcs.
* `brulion://unix-any-test` — unix.

## Typed RPC Methods
";
        verify_documented_contract(good_doc, &cmds, &events, 221).expect("matching doc passes");

        let missing_cmd_doc = good_doc.replace("| `feature_cmd` | – | ok |\n", "");
        let cmd_err = verify_documented_contract(&missing_cmd_doc, &cmds, &events, 221)
            .expect_err("missing command must fail");
        assert!(
            cmd_err.contains("feature_cmd"),
            "unexpected error: {cmd_err}"
        );

        let missing_event_doc = good_doc.replace("* `brulion://beta-watch` — beta.\n", "");
        let ev_err = verify_documented_contract(&missing_event_doc, &cmds, &events, 221)
            .expect_err("missing event must fail");
        assert!(
            ev_err.contains("brulion://beta-watch"),
            "unexpected error: {ev_err}"
        );
    }

    #[test]
    fn all_tauri_event_names_are_valid_tauri_v2_identifiers() {
        // Tauri v2 strictly allows only [A-Za-z0-9\-/:_] in event names (dots fail with
        // IllegalEventName at runtime). Guard every emitted event and event constant here.
        let events = collect_tauri_events_in_src();
        assert!(!events.is_empty(), "expected at least one Tauri event");
        for name in &events {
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
