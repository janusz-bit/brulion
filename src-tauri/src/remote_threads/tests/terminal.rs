use super::*;

#[test]
fn remote_terminal_open_stream_input_resize_and_close_round_trip() {
    // Output chunks intentionally split a multi-byte Polish UTF-8 character (`ż` = C5 BC)
    // across two separate HTTP responses, include ANSI color, and send a DSR `6n` query.
    let full_output: Vec<u8> =
        b"\x1b[32mza\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87\x1b[0m\x1b[6n\r\n".to_vec();
    let split_at = 8; // splits right inside `ż` (`\xc5` | `\xbc`)
    let part1 = full_output[..split_at].to_vec();
    let part2 = full_output[split_at..].to_vec();

    let step = Arc::new(AtomicU64::new(0));
    let received_inputs: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
    let received_resizes: Arc<Mutex<Vec<(u64, u64)>>> = Arc::default();
    let deleted = Arc::new(AtomicBool::new(false));

    let step_h = Arc::clone(&step);
    let inputs_h = Arc::clone(&received_inputs);
    let resizes_h = Arc::clone(&received_resizes);
    let deleted_h = Arc::clone(&deleted);

    let host = FakeHost::start(move |req| {
        let path = req.target.split('?').next().unwrap_or_default();
        match (req.method.as_str(), path) {
            ("POST", "projects/brulion/terminals") => {
                assert_eq!(req.auth, "Bearer bat_phone_token");
                assert_eq!(req.body["columns"], 90);
                assert_eq!(req.body["rows"], 25);
                assert_eq!(req.body["worktree"], "/home/jan/brulion");
                (201, json!({ "terminal": "t_7" }))
            }
            ("GET", "terminals/t_7/output") => {
                let s = step_h.fetch_add(1, Ordering::SeqCst);
                if s == 0 {
                    (
                        200,
                        json!({
                            "from": 0,
                            "data": base64::encode(&part1),
                            "next": part1.len(),
                            "exited": false,
                        }),
                    )
                } else if s == 1 {
                    (
                        200,
                        json!({
                            "from": part1.len(),
                            "data": base64::encode(&part2),
                            "next": part1.len() + part2.len(),
                            "exited": false,
                        }),
                    )
                } else {
                    std::thread::sleep(Duration::from_millis(25));
                    (
                        200,
                        json!({
                            "from": part1.len() + part2.len(),
                            "data": "",
                            "next": part1.len() + part2.len(),
                            "exited": false,
                        }),
                    )
                }
            }
            ("POST", "terminals/t_7/input") => {
                let b64 = req.body["data"].as_str().unwrap_or("");
                let raw = base64::decode_lenient(b64.as_bytes());
                inputs_h.lock().unwrap().push(raw);
                (204, Value::Null)
            }
            ("POST", "terminals/t_7/resize") => {
                let c = req.body["columns"].as_u64().unwrap_or(0);
                let r = req.body["rows"].as_u64().unwrap_or(0);
                resizes_h.lock().unwrap().push((c, r));
                (204, Value::Null)
            }
            ("DELETE", "terminals/t_7") => {
                deleted_h.store(true, Ordering::SeqCst);
                (204, Value::Null)
            }
            _ => (404, api_error_body("not_found", "Not found")),
        }
    });

    let runtime = RemoteTerminalRuntime::with_timings(1, vec![20, 40], 3);
    let dev = host.device("dev_nixos", "nixos");
    let updates: Arc<Mutex<Vec<RemoteTerminalSnapshotDto>>> = Arc::default();
    let updates_cb = Arc::clone(&updates);

    let opened = tauri::async_runtime::block_on(runtime.open_session(
        dev,
        "brulion",
        Some("/home/jan/brulion"),
        None,
        Some(90),
        Some(25),
        None,
        Some(Arc::new(move |snap| {
            updates_cb.lock().unwrap().push(snap);
        })),
    ))
    .expect("open remote terminal");
    assert_eq!(opened.remote_terminal_id, "t_7");
    assert_eq!(opened.state, "running");
    assert_eq!(opened.cols, 90);
    assert_eq!(opened.rows, 25);

    // Wait until split UTF-8 Polish word `zażółć` is cleanly decoded with ANSI green fg.
    let decoded_snap = wait_for("decoded zażółć snapshot", || {
        let guard = updates.lock().unwrap();
        guard
            .iter()
            .rev()
            .find(|s| s.screen_rows.iter().any(|r| r.text.contains("zażółć")))
            .cloned()
    });
    assert!(
        decoded_snap
            .screen_rows
            .iter()
            .flat_map(|r| r.spans.iter())
            .any(|sp| sp.text.contains("zażółć") && sp.fg.as_deref() == Some("ansi-2")),
        "expected green ANSI span for zażółć: {:?}",
        decoded_snap.screen_rows
    );

    // Wait for automatic DSR `6n` reply write-back (`\x1b[1;7R`).
    wait_for("DSR cursor position reply sent to host", || {
        let guard = received_inputs.lock().unwrap();
        guard
            .iter()
            .any(|b| b.starts_with(b"\x1b[") && b.ends_with(b"R"))
            .then_some(())
    });

    // Send Polish AltGr character, Ctrl+C, and paste in strict FIFO order.
    let altgr = PtyKeyModifiersDto {
        shift: false,
        ctrl: true,
        alt: true,
        meta: false,
    };
    let ctrl_only = PtyKeyModifiersDto {
        shift: false,
        ctrl: true,
        alt: false,
        meta: false,
    };
    tauri::async_runtime::block_on(async {
        runtime
            .send_input(&opened.session_id, None, Some("ż"), Some(&altgr), false)
            .await
            .expect("send AltGr ż");
        runtime
            .send_input(&opened.session_id, Some("gęślą"), None, None, true)
            .await
            .expect("send paste");
        runtime
            .send_input(&opened.session_id, None, Some("c"), Some(&ctrl_only), false)
            .await
            .expect("send Ctrl+C");
    });
    let user_inputs: Vec<Vec<u8>> = received_inputs
        .lock()
        .unwrap()
        .iter()
        .filter(|b| !(b.starts_with(b"\x1b[") && b.ends_with(b"R")))
        .cloned()
        .collect();
    assert_eq!(
        user_inputs,
        vec![
            "ż".as_bytes().to_vec(),
            "gęślą".as_bytes().to_vec(),
            vec![0x03],
        ]
    );

    // Resize updates both local terminal grid and remote host.
    let resized =
        tauri::async_runtime::block_on(runtime.resize_session(&opened.session_id, 120, 40))
            .expect("resize remote terminal");
    assert_eq!(resized.cols, 120);
    assert_eq!(resized.rows, 40);
    assert_eq!(*received_resizes.lock().unwrap(), vec![(120, 40)]);

    // Close sends DELETE and is idempotent.
    assert!(tauri::async_runtime::block_on(
        runtime.close_session(&opened.session_id)
    ));
    assert!(deleted.load(Ordering::SeqCst));
    assert!(!tauri::async_runtime::block_on(
        runtime.close_session(&opened.session_id)
    ));
    assert!(runtime.snapshot(&opened.session_id).is_err());
}

#[test]
fn remote_terminal_reconnects_after_transient_drop_and_reports_host_restart() {
    let poll_count = Arc::new(AtomicU64::new(0));
    let seen_froms: Arc<Mutex<Vec<String>>> = Arc::default();
    let poll_c = Arc::clone(&poll_count);
    let froms_h = Arc::clone(&seen_froms);

    let host = FakeHost::start(move |req| {
        let path = req.target.split('?').next().unwrap_or_default();
        match (req.method.as_str(), path) {
            ("POST", "projects/brulion/terminals") => (201, json!({ "terminal": "t_reconn" })),
            ("GET", "terminals/t_reconn/output") => {
                if let Some(q) = req.target.split('?').nth(1) {
                    froms_h.lock().unwrap().push(q.to_owned());
                }
                match poll_c.fetch_add(1, Ordering::SeqCst) {
                    0 => (
                        200,
                        json!({
                            "from": 0,
                            "data": base64::encode(b"before-drop\r\n"),
                            "next": 13,
                            "exited": false,
                        }),
                    ),
                    // Transient 503 outage -> runtime transitions to `reconnecting` and retries.
                    1 => (
                        503,
                        api_error_body("unavailable", "Temporarily unavailable"),
                    ),
                    // Recovered -> resumes cleanly from `from=13`.
                    2 => (
                        200,
                        json!({
                            "from": 13,
                            "data": base64::encode(b"after-recover\r\n"),
                            "next": 28,
                            "exited": false,
                        }),
                    ),
                    // Host restarted -> 404 no_terminal -> runtime transitions to `disconnected`.
                    _ => (
                        404,
                        api_error_body("no_terminal", "No such terminal: its program ended here"),
                    ),
                }
            }
            ("DELETE", "terminals/t_reconn") => (204, Value::Null),
            _ => (404, api_error_body("not_found", "Not found")),
        }
    });

    let runtime = RemoteTerminalRuntime::with_timings(1, vec![15, 25], 4);
    let updates: Arc<Mutex<Vec<RemoteTerminalSnapshotDto>>> = Arc::default();
    let updates_cb = Arc::clone(&updates);

    let opened = tauri::async_runtime::block_on(runtime.open_session(
        host.device("dev_nixos", "nixos"),
        "brulion",
        None,
        None,
        Some(80),
        Some(24),
        None,
        Some(Arc::new(move |snap| {
            updates_cb.lock().unwrap().push(snap);
        })),
    ))
    .expect("open remote terminal");

    // Wait for final `disconnected` transition after recovery + host restart.
    let final_snap = wait_for("disconnected after host restart", || {
        let guard = updates.lock().unwrap();
        guard
            .iter()
            .rev()
            .find(|s| s.state == "disconnected")
            .cloned()
    });
    assert_eq!(final_snap.error_code.as_deref(), Some("no_terminal"));
    assert!(!final_snap.running);
    let screen_text: String = final_snap
        .screen_rows
        .iter()
        .map(|r| r.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(screen_text.contains("before-drop"), "{screen_text}");
    assert!(screen_text.contains("after-recover"), "{screen_text}");

    // Verify transient `reconnecting` state was observed and resumed at `from=13`.
    let states: Vec<String> = updates
        .lock()
        .unwrap()
        .iter()
        .map(|s| s.state.clone())
        .collect();
    assert!(states.iter().any(|s| s == "reconnecting"), "{states:?}");
    let froms = seen_froms.lock().unwrap().clone();
    assert!(
        froms.iter().any(|q| q.starts_with("from=13&")),
        "expected resume from byte offset 13: {froms:?}"
    );
    let _ = tauri::async_runtime::block_on(runtime.close_session(&opened.session_id));
}

#[test]
fn remote_terminal_handles_exit_scope_errors_validation_and_close_all() {
    let deleted_ids: Arc<Mutex<Vec<String>>> = Arc::default();
    let del_h = Arc::clone(&deleted_ids);

    let host = FakeHost::start(move |req| {
        let path = req.target.split('?').next().unwrap_or_default();
        match (req.method.as_str(), path) {
            ("POST", "projects/denied/terminals") => (403, api_error_body("scope", "start")),
            ("POST", "projects/oldhost/terminals") => (
                404,
                api_error_body("no_terminals", "This computer runs no terminals"),
            ),
            ("POST", "projects/exiting/terminals") => (201, json!({ "terminal": "t_exit" })),
            ("GET", "terminals/t_exit/output") => (
                200,
                json!({
                    "from": 0,
                    "data": base64::encode(b"done\r\n"),
                    "next": 6,
                    "exited": true,
                    "exitCode": 7,
                }),
            ),
            ("POST", "projects/live/terminals") => (201, json!({ "terminal": "t_live" })),
            ("GET", "terminals/t_live/output") => {
                std::thread::sleep(Duration::from_millis(30));
                (
                    200,
                    json!({ "from": 0, "data": "", "next": 0, "exited": false }),
                )
            }
            ("DELETE", p) if p.starts_with("terminals/") => {
                let id = p.trim_start_matches("terminals/").to_owned();
                del_h.lock().unwrap().push(id);
                (204, Value::Null)
            }
            _ => (404, api_error_body("not_found", "Not found")),
        }
    });

    // Project path validation rejects traversal and separators.
    assert!(validate_remote_project_id("").is_err());
    assert!(validate_remote_project_id("../etc").is_err());
    assert!(validate_remote_project_id("a/b").is_err());
    assert_eq!(validate_remote_project_id("brulion").unwrap(), "brulion");

    let runtime = RemoteTerminalRuntime::with_timings(1, vec![15], 2);
    let dev = host.device("dev_nixos", "nixos");

    // Scope denial & unsupported host errors are surfaced with their code.
    let scope_err = tauri::async_runtime::block_on(runtime.open_session(
        dev.clone(),
        "denied",
        None,
        None,
        None,
        None,
        None,
        None,
    ))
    .unwrap_err();
    assert!(scope_err.contains("scope"), "{scope_err}");

    let old_err = tauri::async_runtime::block_on(runtime.open_session(
        dev.clone(),
        "oldhost",
        None,
        None,
        None,
        None,
        None,
        None,
    ))
    .unwrap_err();
    assert!(old_err.contains("no_terminals"), "{old_err}");

    // Exiting terminal delivers exitCode and frees the host slot via DELETE.
    let exit_updates: Arc<Mutex<Vec<RemoteTerminalSnapshotDto>>> = Arc::default();
    let exit_cb = Arc::clone(&exit_updates);
    let exiting = tauri::async_runtime::block_on(runtime.open_session(
        dev.clone(),
        "exiting",
        None,
        None,
        None,
        None,
        None,
        Some(Arc::new(move |snap| {
            exit_updates.lock().unwrap().push(snap);
        })),
    ))
    .expect("open exiting terminal");
    let exited = wait_for("exited snapshot", || {
        exit_cb
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|s| s.state == "exited")
            .cloned()
    });
    assert_eq!(exited.exit_code, Some(7));
    assert!(!exited.running);
    wait_for("host DELETE sent after exit", || {
        deleted_ids
            .lock()
            .unwrap()
            .iter()
            .any(|id| id == "t_exit")
            .then_some(())
    });

    // `close_all()` flushes DELETE for every open remote terminal (app shutdown cleanup).
    let _live = tauri::async_runtime::block_on(
        runtime.open_session(dev, "live", None, None, None, None, None, None),
    )
    .expect("open live terminal");
    runtime.close_all();
    assert!(
        deleted_ids.lock().unwrap().iter().any(|id| id == "t_live"),
        "expected close_all() to DELETE t_live: {:?}",
        *deleted_ids.lock().unwrap()
    );
    let _ = tauri::async_runtime::block_on(runtime.close_session(&exiting.session_id));
}
