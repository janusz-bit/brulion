//! Tests for App Lock rejection/redaction, held-request refusal, and `open`/`navigate` routing.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::backend::AppBackend;
use crate::ipc_server::*;

use super::{Stage, ask, silent};

#[test]
fn app_lock_rejects_ipc_note_search_vault_and_mutation_commands() {
    let mut stage = Stage::new(Box::new(|_| None));
    {
        let state = stage.handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend
            .dispatch(
                "lock.configure",
                serde_json::json!({ "newPassphrase": "test-pin-1234" }),
            )
            .expect("configure lock pin");
        backend
            .dispatch("lock.lock", serde_json::json!({}))
            .expect("lock app");
    }

    // `hello` stays allowed while locked.
    let hello = stage.call("hello", serde_json::json!({}));
    assert!(hello.ok, "hello should remain allowed when locked");

    // Vault, note, chat, settings, eval, and UI mutation commands MUST fail with code `"locked"`.
    for (method, params) in [
        ("chats", serde_json::json!({})),
        ("chatStart", serde_json::json!({ "text": "secret" })),
        ("open", serde_json::json!({ "ref": "SecretNote" })),
        ("capture", serde_json::json!({ "text": "quick note" })),
        ("navigate", serde_json::json!({ "route": "journal" })),
        ("settings", serde_json::json!({})),
        ("eval", serde_json::json!({ "code": "return 1" })),
        ("screenshot", serde_json::json!({})),
    ] {
        let reply = stage.call(method, params);
        assert!(
            !reply.ok,
            "IPC method `{method}` must be rejected while app is locked"
        );
        assert_eq!(
            reply.code, "locked",
            "IPC method `{method}` should fail with code 'locked', got: {}",
            reply.code
        );
    }
}

fn set_pin(handle: &AppHandle<tauri::test::MockRuntime>) {
    let state = handle.state::<Mutex<AppBackend>>();
    let mut backend = state.lock().unwrap();
    backend
        .dispatch(
            "lock.configure",
            serde_json::json!({ "newPassphrase": "źdźbło" }),
        )
        .unwrap();
}

fn lock_app(handle: &AppHandle<tauri::test::MockRuntime>) {
    let state = handle.state::<Mutex<AppBackend>>();
    let mut backend = state.lock().unwrap();
    backend
        .dispatch("lock.lock", serde_json::json!({}))
        .unwrap();
    assert!(backend.is_locked());
}

#[test]
fn state_of_a_locked_app_tells_neither_names_nor_texts_of_notes() {
    const LOCK: &str = "lock-screen-overlay";
    let popup = |name: &str, text: &str| serde_json::json!({ "type": "dialog", "objectName": name, "handle": "h1", "text": text });
    let shown = serde_json::json!({
        "currentRoute": { "view": "page", "path": "Zażółć.md", "tag": "gęślą" },
        "canGoBack": true,
        "focusedItem": { "objectName": "block-editor", "text": "gęślą jaźń" },
        "openPopups": [popup("rename-dialog", "Zmień nazwę: Zażółć"), popup(LOCK, "Zablokowane")],
        "lastToasts": [{ "text": "Zapisano „Zażółć”", "kind": "success" }],
        "window": { "width": 1280, "height": 800, "visible": true, "active": true },
        "touchUi": false,
        "qaCoverage": { "destinations": ["page"] },
        "layoutHealth": { "findings": [{ "text": "gęślą jaźń" }] },
        "jsErrors": {
            "since": "2026-07-01T08:00:00.000Z",
            "count": 1,
            "ignored": 0,
            "entries": [{ "message": "Error: Zażółć.md" }],
        },
    });
    let answer = shown.clone();
    let mut stage = Stage::new(Box::new(move |_| Some(Ok(answer.clone()))));
    stage.runtime.report_ui_state(UiLiveState {
        destination: "page".to_owned(),
        page_id: "Zażółć.md".to_owned(),
        page_title: "Zażółć".to_owned(),
        focused: true,
        ..UiLiveState::default()
    });
    set_pin(&stage.handle);

    let open = stage.call("state", serde_json::json!({}));
    assert_eq!(open.result["locked"], false);
    assert_eq!(open.result["pageId"], "Zażółć.md");
    assert_eq!(open.result["pageTitle"], "Zażółć");
    assert_eq!(open.result["openPopups"], shown["openPopups"]);
    assert_eq!(open.result["layoutHealth"], shown["layoutHealth"]);

    lock_app(&stage.handle);
    let locked = stage.call("state", serde_json::json!({}));
    assert!(locked.ok, "{} {}", locked.code, locked.message);
    let told = locked.result.to_string();
    for secret in ["Zażółć", "gęślą", "jaźń"] {
        assert!(!told.contains(secret), "{secret} in {told}");
    }
    // What the script needs to know: that it is locked, in which window and which language.
    let result = &locked.result;
    assert_eq!(result["locked"], true);
    assert_eq!(result["status"], "ready");
    assert_eq!(result["pageId"], "");
    assert_eq!(result["pageTitle"], "");
    assert_eq!(
        result["currentRoute"],
        serde_json::json!({ "view": "page" })
    );
    assert_eq!(
        result["openPopups"],
        serde_json::json!([popup(LOCK, "Zablokowane")])
    );
    assert_eq!(
        result["jsErrors"],
        serde_json::json!({ "since": "2026-07-01T08:00:00.000Z", "count": 1, "ignored": 0, "entries": [] })
    );
    assert_eq!(result["window"], shown["window"]);
    assert_eq!(result["language"], open.result["language"]);
    assert_eq!(result["vault"], open.result["vault"]);
    for left_out in ["focusedItem", "lastToasts", "layoutHealth", "qaCoverage"] {
        assert!(result.get(left_out).is_none(), "{left_out}: {told}");
    }
}

/// Asked for while the app was open and answered once it is locked, each of these would tell
/// a script what the lock hides.
#[test]
fn requests_that_wait_are_refused_when_the_app_locks() {
    let mut stage = Stage::new(silent());
    set_pin(&stage.handle);
    let since = stage.runtime.shared.last_event_id() + 1_000_000;
    let handle = stage.handle.clone();
    let answers = stage.serve(move |socket| {
        let waiting: Vec<_> = [
            (
                "events",
                serde_json::json!({ "since": since, "wait": 20_000 }),
            ),
            (
                "chatLive",
                serde_json::json!({ "since": 1_000_000_000, "timeout": 20_000 }),
            ),
            (
                "waitFor",
                serde_json::json!({ "text": "Zażółć", "ms": 20_000 }),
            ),
        ]
        .into_iter()
        .map(|(method, params)| {
            let socket = socket.clone();
            std::thread::spawn(move || {
                (
                    method,
                    ask(&socket, method, &params, Duration::from_secs(10)),
                )
            })
        })
        .collect();
        std::thread::sleep(Duration::from_millis(200));
        assert!(waiting.iter().all(|w| !w.is_finished()), "all of them wait");
        lock_app(&handle);
        waiting
            .into_iter()
            .map(|w| w.join().unwrap())
            .collect::<Vec<_>>()
    });
    for (method, answer) in answers {
        assert_eq!(answer.code, "locked", "{method}: {answer:?}");
    }
    // The window gives up what it was asked for as well.
    let asked: Vec<String> = stage
        .asked()
        .into_iter()
        .map(|(method, _)| method)
        .collect();
    assert_eq!(asked, ["waitFor", UI_CANCEL_METHOD]);
}

#[test]
fn ipc_open_passes_through_base_and_canvas_files_to_frontend() {
    use tauri::Listener;

    let mut stage = Stage::new(Box::new(|_| None));
    let vault_dir = tempfile::tempdir().unwrap();
    std::fs::write(
        vault_dir.path().join("Projekty.base"),
        "views:\n  - type: table\n    name: Projekty\n",
    )
    .unwrap();
    std::fs::create_dir_all(vault_dir.path().join("canvases")).unwrap();
    std::fs::write(
        vault_dir.path().join("canvases").join("Mapa.canvas"),
        r#"{"nodes":[],"edges":[]}"#,
    )
    .unwrap();

    {
        let state = stage.handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend
            .dispatch(
                "vault.open",
                serde_json::json!({ "path": vault_dir.path().to_string_lossy() }),
            )
            .expect("open temp vault");
    }

    let actions: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&actions);
    stage._app.listen_any(IPC_ACTION_EVENT, move |event| {
        let payload: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
        captured.lock().unwrap().push(payload);
    });

    // Open `.base` directly by filename.
    let open_base = stage.call("open", serde_json::json!({ "ref": "Projekty.base" }));
    assert!(
        open_base.ok,
        "open Projekty.base failed: {}",
        open_base.message
    );
    assert_eq!(open_base.result["path"], "Projekty.base");
    assert_eq!(open_base.result["route"]["path"], "Projekty.base");

    // Open `.canvas` located inside `canvases/` by basename.
    let open_canvas = stage.call("open", serde_json::json!({ "ref": "Mapa.canvas" }));
    assert!(
        open_canvas.ok,
        "open Mapa.canvas failed: {}",
        open_canvas.message
    );
    assert_eq!(open_canvas.result["path"], "canvases/Mapa.canvas");
    assert_eq!(open_canvas.result["route"]["path"], "canvases/Mapa.canvas");

    let emitted = actions.lock().unwrap();
    assert_eq!(emitted.len(), 2);
    assert_eq!(emitted[0]["action"], "open");
    assert_eq!(emitted[0]["path"], "Projekty.base");
    assert_eq!(emitted[0]["target"]["pageId"], "Projekty.base");
    assert_eq!(emitted[1]["action"], "open");
    assert_eq!(emitted[1]["path"], "canvases/Mapa.canvas");
    assert_eq!(emitted[1]["target"]["pageId"], "canvases/Mapa.canvas");
}

#[test]
fn ipc_open_emits_resolved_destination_for_pdf_drawing_attachments_and_encrypted_notes() {
    use tauri::Listener;

    let mut stage = Stage::new(Box::new(|_| None));
    let vault_dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(vault_dir.path().join("zasoby")).unwrap();
    std::fs::create_dir_all(vault_dir.path().join("assets")).unwrap();
    std::fs::write(vault_dir.path().join("zasoby/raport.pdf"), b"%PDF-1.4\n").unwrap();
    std::fs::write(vault_dir.path().join("zasoby/dane.geojson"), b"{}").unwrap();
    std::fs::write(vault_dir.path().join("zasoby/kopia.7z"), b"7z").unwrap();
    std::fs::write(
        vault_dir.path().join("assets/logo.svg"),
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>",
    )
    .unwrap();
    std::fs::write(vault_dir.path().join("Sejf.mdenc"), b"BRL1").unwrap();

    {
        let state = stage.handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend
            .dispatch(
                "vault.open",
                serde_json::json!({ "path": vault_dir.path().to_string_lossy() }),
            )
            .expect("open temp vault");
        backend
            .dispatch(
                "drawing.save",
                serde_json::json!({ "name": "szkic", "width": 800.0, "height": 600.0, "elements": [] }),
            )
            .expect("save drawing");
    }

    let actions: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&actions);
    stage._app.listen_any(IPC_ACTION_EVENT, move |event| {
        let payload: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
        captured.lock().unwrap().push(payload);
    });

    assert!(
        stage
            .call("open", serde_json::json!({ "ref": "raport.pdf#page=3" }))
            .ok
    );
    assert!(
        stage
            .call("open", serde_json::json!({ "ref": "szkic.svg" }))
            .ok
    );
    assert!(
        stage
            .call("open", serde_json::json!({ "ref": "logo.svg" }))
            .ok
    );
    assert!(
        stage
            .call("open", serde_json::json!({ "ref": "dane.geojson" }))
            .ok
    );
    assert!(
        stage
            .call("open", serde_json::json!({ "ref": "kopia.7z" }))
            .ok
    );
    assert!(
        stage
            .call("open", serde_json::json!({ "ref": "Sejf.mdenc" }))
            .ok
    );

    let emitted = actions.lock().unwrap();
    assert_eq!(emitted.len(), 6);
    assert_eq!(emitted[0]["target"]["destination"], "pdf");
    assert_eq!(emitted[0]["target"]["heading"], "page=3");
    assert_eq!(emitted[1]["target"]["destination"], "drawing");
    assert_eq!(emitted[2]["target"]["destination"], "attachments");
    assert_eq!(emitted[3]["target"]["destination"], "attachments");
    assert_eq!(emitted[4]["target"]["destination"], "attachments");
    assert_eq!(emitted[5]["target"]["destination"], "page");
}

#[test]
fn navigate_supports_extension_and_preserves_line_heading_query_in_target_json() {
    assert_eq!(map_view_to_destination("extension"), Some("extension"));
    assert_eq!(map_view_to_destination("ext"), Some("extension"));

    let ext_nav = parse_navigate_params(&serde_json::json!({
        "route": { "view": "extension", "extensionId": "silownia", "viewId": "progress" }
    }))
    .unwrap();
    assert_eq!(ext_nav.destination, "extension");
    assert_eq!(ext_nav.extension_id.as_deref(), Some("silownia"));
    assert_eq!(ext_nav.view_id.as_deref(), Some("progress"));
    assert_eq!(
        ext_nav.to_target_json(),
        serde_json::json!({
            "destination": "extension",
            "extensionId": "silownia",
            "viewId": "progress",
        })
    );
    assert_eq!(
        ext_nav.to_route_json(),
        serde_json::json!({
            "view": "extension",
            "extensionId": "silownia",
            "viewId": "progress",
        })
    );

    let page_nav = parse_navigate_params(&serde_json::json!({
        "route": {
            "view": "page",
            "path": "Zażółć.md",
            "line": 42,
            "heading": "Żółty nagłówek"
        }
    }))
    .unwrap();
    let target = page_nav.to_target_json();
    assert_eq!(target["pageId"], "Zażółć.md");
    assert_eq!(target["line"], 42);
    assert_eq!(target["heading"], "Żółty nagłówek");

    let search_nav = parse_navigate_params(&serde_json::json!({
        "route": { "view": "search", "query": "zażółć gęślą" }
    }))
    .unwrap();
    assert_eq!(search_nav.to_target_json()["query"], "zażółć gęślą");
}
