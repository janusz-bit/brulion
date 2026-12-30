//! Tauri commands exposed by the IPC server module.

use tauri::{AppHandle, Manager, Runtime, State};

use crate::paths::{load_desktop_config, save_desktop_config, vault_state_path};

use super::runtime::{IpcRuntime, IpcStatusDto, IpcUiReplyPayload, UiLiveState};

// ---------------------------------------------------------------------------
// Tauri Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn ipc_get_status(rt: State<'_, IpcRuntime>) -> Result<IpcStatusDto, String> {
    Ok(rt.status())
}

#[tauri::command]
pub fn ipc_set_enabled<R: Runtime>(
    app: AppHandle<R>,
    rt: State<'_, IpcRuntime>,
    enabled: bool,
) -> Result<IpcStatusDto, String> {
    rt.set_enabled(app.clone(), enabled);
    if let Ok(dir) = app
        .path()
        .app_config_dir()
        .or_else(|_| app.path().app_data_dir())
    {
        let sp = vault_state_path(&dir);
        let mut cfg = load_desktop_config(&sp);
        cfg.remote_control = enabled;
        let _ = save_desktop_config(&sp, &cfg);
    }
    Ok(rt.status())
}

#[tauri::command]
pub fn ipc_ui_reply(rt: State<'_, IpcRuntime>, reply: IpcUiReplyPayload) -> Result<(), String> {
    rt.deliver_ui_reply(reply);
    Ok(())
}

/// The shell's `open` and `navigate` the page has not taken yet (it may not have been listening
/// when they were emitted), each with its `seq`; they are no longer kept afterwards.
#[tauri::command]
pub fn ipc_take_pending_actions(
    rt: State<'_, IpcRuntime>,
) -> Result<Vec<serde_json::Value>, String> {
    Ok(rt.take_pending_actions())
}

#[tauri::command]
pub fn ipc_report_ui_state(rt: State<'_, IpcRuntime>, state: UiLiveState) -> Result<(), String> {
    rt.report_ui_state(state);
    Ok(())
}
