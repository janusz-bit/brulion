//! Single-instance `AppMessage` handling (`activate`, `capture`, `today`, `open`, `uri`).

use brulion_ipc::AppMessage;
use tauri::{AppHandle, Emitter, Runtime};

use crate::platform_desktop::{DEEP_LINK_EVENT, DeepLinkAction, handle_incoming_urls};
use crate::tray::reveal_main_window;

use super::params::map_view_to_destination;
use super::runtime::IpcShared;
use super::{IPC_ACTION_EVENT, qt_object_to_serde};

// ---------------------------------------------------------------------------
// Single-instance AppMessage handling (`activate`, `capture`, `today`, `open`, `uri`)
// ---------------------------------------------------------------------------

fn percent_encode_query_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Emits the shell's `open` or `navigate` to the page and keeps it, numbered, until the page takes
/// it (`ipc_take_pending_actions`): a page that is not listening yet — still starting, or loading
/// again — acts on it once it is.
pub(super) fn emit_kept_action<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    payload: serde_json::Value,
) {
    let _ = app.emit(IPC_ACTION_EVENT, shared.keep_action(payload));
}

#[cfg(any(all(unix, not(any(target_os = "android", target_os = "ios"))), test))]
pub(super) fn handle_app_message<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    msg: &AppMessage,
) {
    shared.record_event(
        "ipc.appMessage",
        serde_json::json!({ "verb": msg.verb, "payload": qt_object_to_serde(&msg.payload) }),
    );
    match msg.verb.as_str() {
        "hidden" => {}
        "activate" => reveal_main_window(app),
        "today" => {
            {
                let mut ui = shared.ui_state.lock().unwrap_or_else(|e| e.into_inner());
                ui.destination = "journal".to_owned();
                ui.page_id.clear();
                ui.page_title.clear();
            }
            reveal_main_window(app);
            let _ = handle_incoming_urls(app, &["brulion://today".to_owned()]);
        }
        "capture" => {
            let text = msg.payload.value("text").to_qstring();
            let uri = if text.trim().is_empty() {
                "brulion://capture".to_owned()
            } else {
                format!(
                    "brulion://capture?text={}",
                    percent_encode_query_value(&text)
                )
            };
            let _ = handle_incoming_urls(app, &[uri]);
        }
        "uri" => {
            let uri = msg.payload.value("uri").to_qstring();
            if !uri.trim().is_empty() {
                let _ = handle_incoming_urls(app, &[uri]);
            }
        }
        "open" => {
            reveal_main_window(app);
            let route = msg.payload.value("route");
            let path = route.get("path").to_qstring();
            let page = route.get("page").to_qstring();
            let raw_dest = route.get("destination").to_qstring();
            let raw_view = route.get("view").to_qstring();
            let date = route.get("date").to_qstring();
            let block_id = route.get("blockId").to_qstring();
            let dest_input = if !raw_dest.is_empty() {
                raw_dest
            } else {
                raw_view
            };
            let mapped_dest = map_view_to_destination(&dest_input);
            let is_journal_nav = mapped_dest == Some("journal")
                && (!date.is_empty() || (path.is_empty() && page.is_empty()));
            if is_journal_nav {
                {
                    let mut ui = shared.ui_state.lock().unwrap_or_else(|e| e.into_inner());
                    ui.destination = "journal".to_owned();
                    ui.page_id.clear();
                    ui.page_title.clear();
                }
                let mut target = serde_json::json!({ "destination": "journal" });
                if !date.is_empty() {
                    target["date"] = serde_json::Value::String(date.clone());
                }
                emit_kept_action(
                    app,
                    shared,
                    serde_json::json!({
                        "action": "navigate",
                        "destination": "journal",
                        "target": target,
                        "params": qt_object_to_serde(&msg.payload),
                    }),
                );
            } else {
                let effective_path = if !path.is_empty() {
                    path.clone()
                } else {
                    page.clone()
                };
                if !effective_path.is_empty() {
                    let mut ui = shared.ui_state.lock().unwrap_or_else(|e| e.into_inner());
                    ui.destination = "page".to_owned();
                    ui.page_id = effective_path.clone();
                } else if let Some(d) = mapped_dest {
                    let mut ui = shared.ui_state.lock().unwrap_or_else(|e| e.into_inner());
                    ui.destination = d.to_owned();
                    ui.page_id.clear();
                }
                let action = DeepLinkAction {
                    raw_url: "brulion://open".to_owned(),
                    kind: if mapped_dest.is_some()
                        && mapped_dest != Some("page")
                        && path.is_empty()
                        && page.is_empty()
                    {
                        "navigate".to_owned()
                    } else {
                        "open".to_owned()
                    },
                    path: (!path.is_empty()).then_some(path),
                    page: (!page.is_empty()).then_some(page),
                    title: None,
                    folder: None,
                    content: None,
                    text: None,
                    target: (!block_id.is_empty()).then_some(block_id),
                    code: None,
                    host: None,
                    destination: mapped_dest.map(str::to_owned),
                    seq: 0,
                };
                let _ = app.emit(DEEP_LINK_EVENT, &action);
            }
        }
        _ => {}
    }
}
