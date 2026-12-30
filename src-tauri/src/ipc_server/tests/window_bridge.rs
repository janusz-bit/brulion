//! Tests for the window round-trip bridge, screenshots, kept actions, and state merging.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use brulion_ipc::protocol::control_error;
use tauri::Manager;

use crate::backend::AppBackend;
use crate::ipc_server::bridge::write_screenshot;
use crate::ipc_server::runtime::IpcShared;
use crate::ipc_server::*;

use super::{Stage, ask, silent};

#[test]
fn a_window_method_reaches_the_window_under_its_own_name() {
    let mut stage = Stage::new(Box::new(|request| {
        Some(Ok(serde_json::json!({
            "items": [{ "handle": "h1", "text": "Zażółć gęślą jaźń" }],
            "total": 1,
            "echo": request.method,
        })))
    }));
    let params = serde_json::json!({ "text": "Zażółć", "exact": true, "limit": 5 });
    let answer = stage.call("find", params.clone());
    assert!(answer.ok, "{} {}", answer.code, answer.message);
    assert_eq!(answer.result["total"], 1);
    assert_eq!(answer.result["items"][0]["text"], "Zażółć gęślą jaźń");
    // Not `ui.find`, not `app.ui.find`: the name the page's bridge answers to.
    assert_eq!(stage.asked(), vec![("find".to_owned(), params)]);

    for method in UI_CONTROL_METHODS {
        let params = match *method {
            "type" => serde_json::json!({ "text": "ąę" }),
            "paste" => serde_json::json!({ "html": "<b>ąę</b>", "text": "ąę" }),
            "key" => serde_json::json!({ "sequence": "Ctrl+K" }),
            "drag" => {
                serde_json::json!({ "from": { "x": 1, "y": 1 }, "to": { "x": 9, "y": 9 } })
            }
            "click" | "longPress" | "doubleClick" => serde_json::json!({ "x": 1, "y": 1 }),
            "setProperty" => {
                serde_json::json!({ "handle": "h1", "name": "opacity", "value": 1 })
            }
            "find" => serde_json::json!({ "text": "x" }),
            "scroll" => serde_json::json!({ "dy": 120 }),
            "waitFor" => serde_json::json!({ "idle": true }),
            _ => serde_json::json!({}),
        };
        let answer = stage.call(method, params);
        assert!(answer.ok, "{method}: {} {}", answer.code, answer.message);
        assert_eq!(answer.result["echo"], *method);
    }
}

#[test]
fn the_windows_error_comes_back_with_its_details() {
    let mut stage = Stage::new(Box::new(|_| {
        Some(Err(MethodFailure::new(
            control_error::OFF_SCREEN,
            "The item is outside the window",
        )
        .with_details(
            serde_json::json!({ "item": { "handle": "h7" }, "param": "to" }),
        )))
    }));
    let answer = stage.call("click", serde_json::json!({ "text": "Zapisz" }));
    assert!(!answer.ok);
    assert_eq!(answer.code, control_error::OFF_SCREEN);
    assert_eq!(answer.message, "The item is outside the window");
    assert_eq!(answer.details["item"]["handle"], "h7");
    assert_eq!(answer.details["param"], "to");
}

#[test]
fn a_window_that_does_not_answer_is_a_timeout() {
    let mut stage = Stage::new(silent());
    stage.pump.max_wait = Some(Duration::from_millis(60));
    let answer = stage.call("find", serde_json::json!({ "text": "x" }));
    assert!(!answer.ok);
    assert_eq!(answer.code, control_error::TIMEOUT);
    assert_eq!(answer.message, "The window did not answer `find` in time");
    assert!(stage.pump.pending.is_empty());
}

#[test]
fn a_long_wait_does_not_hold_up_other_requests_and_ends_when_its_client_leaves() {
    let mut stage = Stage::new(silent());
    let waited = stage.serve(|socket| {
        let waiting_socket = socket.clone();
        // This client gives up after a moment; the window never answers its wait.
        let waiter = std::thread::spawn(move || {
            ask(
                &waiting_socket,
                "waitFor",
                &serde_json::json!({ "text": "Nigdy", "ms": 60_000 }),
                Duration::from_millis(600),
            )
        });
        std::thread::sleep(Duration::from_millis(150));
        let started = Instant::now();
        let hello = ask(
            &socket,
            "hello",
            &serde_json::json!({}),
            Duration::from_secs(5),
        );
        let took = started.elapsed();
        (waiter.join().unwrap(), hello, took)
    });
    let (waited, hello, took) = (waited.0, waited.1, waited.2);
    assert!(hello.ok, "{}", hello.message);
    // Answered while the other client still waited (it gives up 450 ms later).
    assert!(took < Duration::from_millis(300), "hello waited {took:?}");
    assert!(!waited.ok);

    // The waiting client is gone: the window is told to drop what it was doing for it.
    for _ in 0..50 {
        stage.turn();
        std::thread::sleep(Duration::from_millis(2));
    }
    let asked = stage.asked.lock().unwrap().clone();
    assert_eq!(asked[0].method, "waitFor");
    let cancel = asked.iter().find(|r| r.method == UI_CANCEL_METHOD).unwrap();
    assert_eq!(cancel.params["reqId"], asked[0].req_id);
    assert!(stage.pump.pending.is_empty());
}

#[test]
fn wait_for_gets_its_route_as_the_page_names_routes() {
    let mut stage = Stage::new(Box::new(|_| Some(Ok(serde_json::json!({ "waitedMs": 0 })))));
    let answer = stage.call(
        "waitFor",
        serde_json::json!({ "route": "all-pages", "ms": 100 }),
    );
    assert!(answer.ok, "{}", answer.message);
    let answer = stage.call(
        "waitFor",
        serde_json::json!({ "route": { "view": "tags", "tag": "#zażółć" }, "idle": true }),
    );
    assert!(answer.ok, "{}", answer.message);
    let asked = stage.asked();
    assert_eq!(
        asked[0].1["route"],
        serde_json::json!({ "destination": "allPages" })
    );
    assert_eq!(asked[0].1["ms"], 100);
    assert_eq!(
        asked[1].1["route"],
        serde_json::json!({ "destination": "tags", "tag": "zażółć" })
    );
    assert_eq!(asked[1].1["idle"], true);

    let answer = stage.call("waitFor", serde_json::json!({ "route": "nie-ma-takiego" }));
    assert_eq!(answer.code, control_error::BAD_PARAMS);
    assert_eq!(answer.details["param"], "route");
    assert_eq!(stage.asked().len(), 2);
}

#[test]
fn state_holds_what_the_shell_knows_and_what_the_window_shows() {
    let mut stage = Stage::new(Box::new(|request| {
        assert_eq!(request.method, UI_STATE_METHOD);
        Some(Ok(serde_json::json!({
            "currentRoute": { "view": "calendar", "date": "2026-12-11" },
            "focusedItem": { "handle": "h3", "text": "Szukaj…" },
            "openPopups": [{ "type": "dialog", "objectName": "palette" }],
            "lastToasts": [{ "text": "Zapisano żółć", "kind": "success" }],
            "window": { "width": 1200, "height": 800, "active": true },
            "somethingElse": "is not passed on",
        })))
    }));
    let answer = stage.call("state", serde_json::json!({}));
    assert!(answer.ok, "{}", answer.message);
    assert_eq!(answer.result["status"], "ready");
    assert_eq!(answer.result["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(answer.result["currentRoute"]["view"], "calendar");
    assert_eq!(answer.result["focusedItem"]["text"], "Szukaj…");
    assert_eq!(answer.result["openPopups"][0]["objectName"], "palette");
    assert_eq!(answer.result["lastToasts"][0]["text"], "Zapisano żółć");
    assert_eq!(answer.result["window"]["width"], 1200);
    assert!(answer.result.get("somethingElse").is_none());

    // A window that is still loading: the state is the shell's alone, not an error.
    let mut stage = Stage::new(silent());
    stage.pump.max_wait = Some(Duration::from_millis(60));
    let answer = stage.call("state", serde_json::json!({}));
    assert!(answer.ok, "{}", answer.message);
    assert_eq!(answer.result["currentRoute"]["view"], "journal");
    assert!(answer.result.get("window").is_none());
}

#[test]
fn a_screenshot_waits_for_the_page_to_settle_and_needs_a_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut stage = Stage::new(Box::new(|_| {
        Some(Ok(
            serde_json::json!({ "settled": true, "devicePixelRatio": 2.0 }),
        ))
    }));

    let answer = stage.call("screenshot", serde_json::json!({ "path": "zrzut.png" }));
    assert_eq!(answer.code, control_error::BAD_PARAMS);
    assert_eq!(answer.message, "The path is absolute");
    assert_eq!(answer.details["param"], "path");
    // A path that will not do never reaches the window.
    assert!(stage.asked().is_empty());

    let target = dir.path().join("zrzut żółć.png");
    let answer = stage.call("screenshot", serde_json::json!({ "path": target }));
    assert_eq!(stage.asked()[0].0, UI_SETTLE_METHOD);
    // (The mock runtime has no window: with one the picture is written — the real app's
    // test, tests/desktop, checks the file.)
    assert_eq!(answer.code, control_error::NOT_READY);
    assert_eq!(answer.message, "The window is not there yet");
    assert!(!target.exists());
}

#[test]
fn a_property_written_is_a_change_that_revert_writes_back() {
    let mut stage = Stage::new(Box::new(|request| {
        Some(Ok(serde_json::json!({
            "handle": request.params["handle"],
            "name": request.params["name"],
            "before": "1",
            "after": request.params["value"],
        })))
    }));
    let answer = stage.call(
        "setProperty",
        serde_json::json!({ "handle": "h4", "name": "opacity", "value": "0.5" }),
    );
    assert!(answer.ok, "{}", answer.message);
    assert_eq!(answer.result["after"], "0.5");

    let changes = stage.call("changes", serde_json::json!({}));
    let change = &changes.result["changes"][0];
    assert_eq!(change["method"], "setProperty");
    assert_eq!(change["client"], "test-client");
    assert_eq!(
        change["before"],
        serde_json::json!({ "handle": "h4", "name": "opacity", "value": "1" })
    );

    let reverted = stage.call("revert", serde_json::json!({}));
    assert!(reverted.ok, "{}", reverted.message);
    assert_eq!(
        stage.asked().last().unwrap(),
        &(
            "setProperty".to_owned(),
            serde_json::json!({ "handle": "h4", "name": "opacity", "value": "1" })
        )
    );
}

#[test]
fn the_window_gets_as_long_as_the_method_takes() {
    let ms = |method: &str, params: serde_json::Value| ui_timeout(method, &params).as_millis();
    assert_eq!(ms("find", serde_json::json!({})), 15_000);
    assert_eq!(ms("waitFor", serde_json::json!({})), 10_000);
    assert_eq!(ms("waitFor", serde_json::json!({ "ms": 60_000 })), 65_000);
    assert_eq!(
        ms("waitFor", serde_json::json!({ "ms": 999_999_999 })),
        125_000
    );
    assert_eq!(ms("type", serde_json::json!({ "text": "żółć" })), 25_120);
    assert_eq!(
        ms("type", serde_json::json!({ "text": "x".repeat(100_000) })),
        900_000
    );
    assert_eq!(ms("longPress", serde_json::json!({ "ms": 3000 })), 18_000);
    assert_eq!(ms("drag", serde_json::json!({ "holdMs": 500 })), 15_500);
}

#[test]
fn a_screenshot_goes_where_asked_or_into_the_private_runtime_folder() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_string_lossy().into_owned();
    let file = |params: serde_json::Value, runtime: &str| {
        screenshot_file(&params, runtime, "20261211-183000-007")
    };

    assert_eq!(
        file(serde_json::json!({}), &folder).unwrap(),
        dir.path()
            .join("brulion-screenshots")
            .join("screenshot-20261211-183000-007.png")
    );
    let none = file(serde_json::json!({ "path": "  " }), "").unwrap_err();
    assert_eq!(none.code, control_error::BAD_PARAMS);
    assert!(none.message.contains("XDG_RUNTIME_DIR"), "{}", none.message);

    let given = dir.path().join("Zrzut ekranu.PNG");
    assert_eq!(
        file(serde_json::json!({ "path": given }), "").unwrap(),
        given
    );
    for (path, why) in [
        ("zrzut.png".to_owned(), "The path is absolute"),
        (format!("{folder}/zrzut.jpg"), "The path ends with .png"),
        (format!("{folder}/nie-ma/zrzut.png"), "does not exist"),
    ] {
        let refused = file(serde_json::json!({ "path": path }), &folder).unwrap_err();
        assert_eq!(refused.code, control_error::BAD_PARAMS);
        assert!(refused.message.contains(why), "{}", refused.message);
        assert_eq!(refused.details["param"], "path");
    }
}

#[test]
fn a_screenshot_file_replaces_the_one_before_in_a_folder_of_the_users_own() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("brulion-screenshots").join("a.png");
    write_screenshot(&file, b"first").unwrap();
    write_screenshot(&file, b"second picture").unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"second picture");
    let folder = file.parent().unwrap();
    assert_eq!(
        std::fs::metadata(folder).unwrap().permissions().mode() & 0o777,
        0o700
    );
    // Nothing half written is left beside it.
    let names: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from("a.png")]);

    let blocked = dir.path().join("a-file");
    std::fs::write(&blocked, b"x").unwrap();
    let failure = write_screenshot(&blocked.join("b.png"), b"x").unwrap_err();
    assert_eq!(failure.code, control_error::FAILED);
}

#[test]
fn open_and_navigate_sent_before_the_page_listens_are_kept_for_it_numbered() {
    use tauri::Listener;

    let mut stage = Stage::new(silent());
    let vault_dir = tempfile::tempdir().unwrap();
    std::fs::write(
        vault_dir.path().join("Żółta łąka nad rzeką.md"),
        "- Kaczeńce i źdźbła traw\n",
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

    // Nobody listens yet, as while the page starts: the client is answered all the same.
    let tasks = stage.call("navigate", serde_json::json!({ "route": "tasks" }));
    assert!(tasks.ok, "{}", tasks.message);
    let page = stage.call("open", serde_json::json!({ "ref": "Żółta łąka nad rzeką" }));
    assert!(page.ok, "{}", page.message);
    // A palette command is not kept: only where the window goes is.
    let _ = stage.call("command", serde_json::json!({ "id": "toggle-focus" }));

    let kept = stage.runtime.take_pending_actions();
    assert_eq!(kept.len(), 2, "{kept:#?}");
    assert_eq!(kept[0]["action"], "navigate");
    assert_eq!(kept[0]["destination"], "tasks");
    assert_eq!(kept[0]["seq"], 1);
    assert_eq!(kept[1]["action"], "open");
    assert_eq!(kept[1]["path"], "Żółta łąka nad rzeką.md");
    assert_eq!(kept[1]["seq"], 2);
    // Taken once.
    assert!(stage.runtime.take_pending_actions().is_empty());

    // A page that listens hears the action with the number it is kept under.
    let heard: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
    let noted = Arc::clone(&heard);
    stage._app.listen_any(IPC_ACTION_EVENT, move |event| {
        noted
            .lock()
            .unwrap()
            .push(serde_json::from_str(event.payload()).unwrap());
    });
    let calendar = stage.call("navigate", serde_json::json!({ "route": "calendar" }));
    assert!(calendar.ok, "{}", calendar.message);
    let heard = heard.lock().unwrap().clone();
    let kept = stage.runtime.take_pending_actions();
    assert_eq!(heard.len(), 1, "{heard:#?}");
    // Numbers go on, taken or not, and what is heard is what is kept.
    assert_eq!(heard[0]["seq"], 3);
    assert_eq!(kept, heard);
}

#[test]
fn the_kept_actions_are_few_and_the_oldest_go_first() {
    let shared = IpcShared::new("test".to_owned(), String::new(), true);
    for i in 0..40 {
        let emitted = shared.keep_action(serde_json::json!({
            "action": "navigate",
            "destination": if i % 2 == 0 { "tasks" } else { "calendar" },
        }));
        assert_eq!(emitted["seq"], i + 1);
    }
    let kept = shared.take_pending_actions();
    assert_eq!(kept.len(), MAX_PENDING_ACTIONS);
    assert_eq!(kept.first().map(|a| a["seq"].clone()), Some(9.into()));
    assert_eq!(kept.last().map(|a| a["seq"].clone()), Some(40.into()));
    assert!(shared.take_pending_actions().is_empty());
}

#[test]
fn merge_window_state_forwards_qa_coverage_and_layout_health() {
    let base = serde_json::json!({ "status": "ready" });
    let window = serde_json::json!({
        "qaCoverage": {
            "destinations": ["journal", "settings"],
            "settingsSections": ["appearance"],
        },
        "layoutHealth": {
            "scrollWidth": 1200,
            "clientWidth": 1200,
            "overflow": false,
            "renderError": null,
        },
        "ignoredExtra": true,
    });
    let merged = merge_window_state(base, Some(&window));
    let expected = serde_json::json!(["journal", "settings"]);
    assert_eq!(merged["qaCoverage"]["destinations"], expected);
    assert_eq!(merged["layoutHealth"]["overflow"], false);
    assert!(merged.get("ignoredExtra").is_none());
}

#[test]
fn merge_window_state_forwards_js_errors_with_secrets_masked() {
    let base = serde_json::json!({ "status": "ready" });
    let window = serde_json::json!({
        "jsErrors": {
            "since": "2026-12-21T00:00:00.000Z",
            "count": 2,
            "ignored": 0,
            "entries": [
                {
                    "kind": "unhandledrejection",
                    "message": "Error: PROPFIND https://anna:tajne-haslo@chmura.example/dav/Zażółć nie powiodło się",
                    "source": "index.js",
                    "line": 12,
                    "column": 34,
                    "at": "2026-12-21T00:00:01.000Z"
                },
                {
                    "kind": "error",
                    "message": "TypeError: żółw is undefined",
                    "source": "index.js",
                    "line": 56,
                    "column": 7,
                    "at": "2026-12-21T00:00:02.000Z"
                },
                "not an entry"
            ]
        }
    });
    let merged = merge_window_state(base, Some(&window));
    assert_eq!(merged["jsErrors"]["count"], 2);
    let first_message = merged["jsErrors"]["entries"][0]["message"]
        .as_str()
        .expect("first message string");
    assert!(!first_message.contains("tajne-haslo"));
    assert!(first_message.contains("https://***@chmura.example/dav/Zażółć"));
    assert_eq!(
        merged["jsErrors"]["entries"][1]["message"],
        "TypeError: żółw is undefined"
    );
    assert_eq!(merged["jsErrors"]["entries"][2], "not an entry");

    let malformed = merge_window_state(
        serde_json::json!({}),
        Some(&serde_json::json!({ "jsErrors": 7 })),
    );
    assert_eq!(malformed["jsErrors"], 7);
}
