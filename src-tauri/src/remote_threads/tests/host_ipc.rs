use super::*;

#[cfg(unix)]
#[test]
fn host_chat_ipc_orchestrates_worktree_page_notes_access_thread_options_delegate_and_wake() {
    let dir = tempfile::tempdir().unwrap();
    let vault_dir = dir.path().join("vault");
    let docs_dir = dir.path().join("docs");
    let repo_dir = dir.path().join("repo-zolty-sklep");
    let state_path = dir.path().join("shell-state.json");
    std::fs::create_dir_all(vault_dir.join("Notatki")).unwrap();
    std::fs::create_dir_all(&docs_dir).unwrap();
    std::fs::create_dir_all(&repo_dir).unwrap();
    std::fs::write(
        vault_dir.join("Notatki/Żółw.md"),
        "# Specyfikacja żółwia\n- Wymóg: ąćęłńóśźż\n",
    )
    .unwrap();

    for args in [
        vec!["init", "-b", "main"],
        vec!["config", "user.email", "test@brulion.local"],
        vec!["config", "user.name", "Test"],
    ] {
        let out = std::process::Command::new("git")
            .args(&args)
            .current_dir(&repo_dir)
            .output()
            .expect("git init");
        assert!(out.status.success());
    }
    std::fs::write(repo_dir.join("lib.rs"), "pub fn zolw() {}\n").unwrap();
    for args in [vec!["add", "lib.rs"], vec!["commit", "-m", "init"]] {
        let out = std::process::Command::new("git")
            .args(&args)
            .current_dir(&repo_dir)
            .output()
            .expect("git commit");
        assert!(out.status.success());
    }

    // Mock ACP agent supporting initialize, session/new (with configOptions),
    // session/set_config_option, and session/prompt.
    let log_a = dir.path().join("ipc-wire-a.jsonl");
    let log_b = dir.path().join("ipc-wire-b.jsonl");
    let script_path = dir.path().join("mock-acp-ipc.py");
    let script = r#"import json, sys

log_path = sys.argv[1]
agent_label = sys.argv[2]
current_mode = "code"

def log(obj):
    with open(log_path, "a", encoding="utf-8") as f:
        f.write(json.dumps(obj, ensure_ascii=False) + "\n")

def send(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    log(msg)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": 1,
                "agentInfo": {"name": agent_label, "version": "1.0.0"},
                "agentCapabilities": {"loadSession": True},
            },
        })
    elif method == "session/new":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "sessionId": f"acp_sess_{agent_label}",
                "configOptions": [
                    {
                        "id": "mode",
                        "name": "Mode",
                        "type": "select",
                        "currentValue": current_mode,
                        "options": [
                            {"value": "code", "name": "Code"},
                            {"value": "plan", "name": "Plan"},
                        ],
                    }
                ],
            },
        })
    elif method == "session/set_config_option":
        current_mode = params.get("value", current_mode)
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "configOptions": [
                    {
                        "id": "mode",
                        "name": "Mode",
                        "type": "select",
                        "currentValue": current_mode,
                        "options": [
                            {"value": "code", "name": "Code"},
                            {"value": "plan", "name": "Plan"},
                        ],
                    }
                ],
            },
        })
    elif method == "session/prompt":
        text = " ".join(b.get("text", "") for b in params.get("prompt", []))
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": params.get("sessionId", "s1"),
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": f"[{agent_label}:{current_mode}] OK: {text}"},
                },
            },
        })
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
"#;
    std::fs::write(&script_path, script).unwrap();

    let app = tauri::test::mock_app();
    let backend = AppBackend::with_paths(
        Some(state_path.clone()),
        Some(vault_dir.clone()),
        Some(docs_dir),
    );
    let code_mode = CodeModeRuntime::from_persisted(
        Some(state_path.clone()),
        crate::paths::PersistedCodeModeState {
            code_projects: vec![crate::paths::PersistedCodeProject {
                id: "zolty-sklep".to_owned(),
                name: "Żółty Sklep".to_owned(),
                root_path: repo_dir.to_string_lossy().into_owned(),
                added_at: "2026-12-19T00:00:00Z".to_owned(),
            }],
        },
    );
    let acp_rt = AcpAgentsRuntime::with_paths(Some(state_path), None, None);
    acp_rt
        .manage_custom_agents(
            "add",
            Some("mock-a".to_owned()),
            Some("Mock A".to_owned()),
            Some("python3".to_owned()),
            Some(vec![
                script_path.to_string_lossy().into_owned(),
                log_a.to_string_lossy().into_owned(),
                "MockA".to_owned(),
            ]),
        )
        .expect("register mock-a");
    acp_rt
        .manage_custom_agents(
            "add",
            Some("mock-b".to_owned()),
            Some("Mock B".to_owned()),
            Some("python3".to_owned()),
            Some(vec![
                script_path.to_string_lossy().into_owned(),
                log_b.to_string_lossy().into_owned(),
                "MockB".to_owned(),
            ]),
        )
        .expect("register mock-b");

    app.manage(Mutex::new(backend));
    app.manage(code_mode);
    app.manage(acp_rt);
    let handle = app.handle().clone();

    // 1. Validation errors: bad envMode, missing parent, missing page.
    let bad_env =
        host_chat_start(&handle, &json!({ "text": "Test", "envMode": "docker" })).unwrap_err();
    assert_eq!(bad_env.0, control_error::BAD_PARAMS);

    let bad_parent = host_chat_start(
        &handle,
        &json!({ "text": "Test", "parent": "AI/thread--nie-ma.md" }),
    )
    .unwrap_err();
    assert_eq!(bad_parent.0, control_error::NOT_FOUND);

    let bad_page = host_chat_start(
        &handle,
        &json!({ "text": "Test", "page": "Notatki/NieMa.md" }),
    )
    .unwrap_err();
    assert_eq!(bad_page.0, control_error::NOT_FOUND);

    // 2. Start a Code project ACP conversation with `envMode: "worktree"`, `notesAccess: false`,
    //    and Polish `page: "Notatki/Żółw.md"`.
    let started = host_chat_start(
        &handle,
        &json!({
            "text": "Sprawdź żółty sklep",
            "partner": "acp:mock-a",
            "project": "Żółty Sklep",
            "envMode": "worktree",
            "notesAccess": false,
            "page": "Notatki/Żółw.md"
        }),
    )
    .expect("host_chat_start worktree");
    let first_sid = started["sessionId"].as_str().expect("sessionId").to_owned();
    let thread_path = started["threadPath"]
        .as_str()
        .expect("threadPath")
        .to_owned();
    let thread_id = started["thread"]["id"]
        .as_str()
        .expect("thread id")
        .to_owned();
    let wt_path = started["worktreePath"]
        .as_str()
        .expect("worktreePath")
        .to_owned();
    let wt_branch = started["branch"].as_str().expect("branch").to_owned();
    assert_eq!(started["envMode"], "worktree");
    assert_eq!(started["notesAccess"], false);
    assert_eq!(started["page"], "Notatki/Żółw.md");
    assert!(
        Path::new(&wt_path).is_dir(),
        "worktree should exist at {wt_path}"
    );

    wait_for("first worktree turn completes", || {
        let acp = handle.state::<AcpAgentsRuntime>();
        let poll = acp.session_poll_by_id(&first_sid)?;
        if poll.status != "ready" {
            return None;
        }
        let _ = mirror_acp_session(&handle, &first_sid);
        let saved = load_saved_threads(&handle)
            .into_iter()
            .find(|t| t.id == thread_id)?;
        (saved.messages.len() >= 2).then_some(())
    });

    // Verify the attached Polish page context reached mock-a's first prompt.
    let wire_a = std::fs::read_to_string(&log_a).unwrap_or_default();
    assert!(
        wire_a.contains("Specyfikacja żółwia") && wire_a.contains("ąćęłńóśźż"),
        "expected attached Polish page context in ACP wire log: {wire_a}"
    );

    // 3. `host_chat_option` MUST accept `AI/thread--*.md` (linked to live ACP session)
    //    for an ACP config option (`mode` -> `plan`).
    let opt_res = host_chat_option(
        &handle,
        &json!({
            "path": thread_path,
            "option": "mode",
            "value": "plan"
        }),
    )
    .expect("chatOption on AI/thread--*.md");
    assert_eq!(opt_res["path"], thread_path);
    assert_eq!(opt_res["option"], "mode");
    assert_eq!(opt_res["value"], "plan");

    // 4. `host_chat_option` with `option: "notesAccess", value: "true"` restarts the idle
    //    ACP session cleanly with handoff context!
    let notes_res = host_chat_option(
        &handle,
        &json!({
            "path": thread_path,
            "option": "notesAccess",
            "value": "true"
        }),
    )
    .expect("chatOption notesAccess=true");
    assert_eq!(notes_res["ok"], true);
    assert_eq!(notes_res["notesAccess"], true);
    assert_eq!(notes_res["restarted"], true);
    let restarted_sid = notes_res["sessionId"]
        .as_str()
        .expect("restarted sessionId")
        .to_owned();
    assert_ne!(restarted_sid, first_sid);

    wait_for("restarted parent ACP session ready", || {
        let acp = handle.state::<AcpAgentsRuntime>();
        let poll = acp.session_poll_by_id(&restarted_sid)?;
        (poll.status == "ready").then_some(())
    });

    // 5. Delegate via `host_chat_start` with `parent` (using `AI/thread--*.md`),
    //    `partner: "acp:mock-b"`, `envMode: "same"`, and `wake: true`.
    let child = host_chat_start(
        &handle,
        &json!({
            "text": "Napisz testy dla żółtego sklepu",
            "parent": thread_path,
            "partner": "acp:mock-b",
            "envMode": "same",
            "wake": true
        }),
    )
    .expect("host_chat_start delegated child");
    let child_sid = child["sessionId"]
        .as_str()
        .expect("child sessionId")
        .to_owned();
    let child_path = child["path"].as_str().expect("child path").to_owned();
    let child_tid = child["thread"]["id"]
        .as_str()
        .expect("child thread id")
        .to_owned();
    assert_eq!(child["parentThreadId"], thread_id);
    assert_eq!(child["parent"], thread_path);
    assert_eq!(child["notesAccess"], true);
    assert_eq!(child["workingDir"], wt_path);

    // 6. `host_chat_list` with `parent` returns ONLY the delegated child (both when queried
    //    by `AI/thread--*.md` and by `AI/acp--*.md`).
    for parent_ref in [
        thread_path.as_str(),
        acp_session_path(&restarted_sid).as_str(),
    ] {
        let listed = host_chat_list(&handle, &json!({ "parent": parent_ref }))
            .expect("host_chat_list parent filter");
        let convs = listed["conversations"].as_array().expect("conversations");
        assert_eq!(convs.len(), 1, "parent_ref={parent_ref}: {convs:?}");
        assert_eq!(convs[0]["path"], child_path);
        assert_eq!(convs[0]["parent"], thread_path);
        assert_eq!(convs[0]["parentThreadId"], thread_id);
        assert_eq!(convs[0]["notesAccess"], true);
        assert_eq!(listed["total"], 1);
        let threads_arr = listed["threads"].as_array().expect("threads");
        assert_eq!(threads_arr.len(), 1);
        assert_eq!(threads_arr[0]["id"], child_tid);
    }

    // 7. Once mock-b completes its turn, `wake: true` automatically wakes the parent
    //    restarted ACP session (`restarted_sid`) with a summary referencing `child_path`!
    wait_for("child completes and wakes parent ACP session", || {
        let acp = handle.state::<AcpAgentsRuntime>();
        let child_poll = acp.session_poll_by_id(&child_sid)?;
        if child_poll.status != "ready" {
            return None;
        }
        let _ = mirror_acp_session(&handle, &child_sid);
        let parent_live = acp.session_live_by_id(&restarted_sid)?;
        parent_live
            .messages
            .iter()
            .any(|m| m.role == "user" && m.text.contains(&child_path))
            .then_some(())
    });

    // Clean up live ACP sessions and created git worktree cleanly.
    let acp = handle.state::<AcpAgentsRuntime>();
    let _ = acp.stop_session_sync(&child_sid);
    let _ = acp.stop_session_sync(&restarted_sid);
    let _ = std::process::Command::new("git")
        .args(["worktree", "remove", "--force", &wt_path])
        .current_dir(&repo_dir)
        .output();
    let _ = std::process::Command::new("git")
        .args(["branch", "-D", &wt_branch])
        .current_dir(&repo_dir)
        .output();
}

#[test]
fn host_chat_send_resumes_stopped_acp_thread_with_merged_history_and_stable_path() {
    let dir = tempfile::tempdir().unwrap();
    let vault_dir = dir.path().join("vault");
    let docs_dir = dir.path().join("docs");
    let repo_dir = dir.path().join("repo-resume");
    let state_path = dir.path().join("state.json");
    std::fs::create_dir_all(&vault_dir).unwrap();
    std::fs::create_dir_all(&docs_dir).unwrap();
    std::fs::create_dir_all(&repo_dir).unwrap();

    let script_path = dir.path().join("mock_resume_acp.py");
    let log_path = dir.path().join("mock_resume_wire.jsonl");
    let script = r#"import json, sys
log_path = sys.argv[1]
def log(ev):
    with open(log_path, "a", encoding="utf-8") as f:
        f.write(json.dumps(ev, ensure_ascii=False) + "\n")
def send(msg):
    sys.stdout.write(json.dumps(msg, ensure_ascii=False) + "\n")
    sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    req = json.loads(line)
    log(req)
    req_id = req.get("id")
    method = req.get("method", "")
    params = req.get("params") or {}
    if method == "initialize":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": 1,
                "agentInfo": {"name": "MockResume", "version": "1.0"},
                "agentCapabilities": {"loadSession": True},
            },
        })
    elif method in ("session/new", "session/load", "session/resume"):
        sid = params.get("sessionId") or "acp-resume-sid-1"
        send({"jsonrpc": "2.0", "id": req_id, "result": {"sessionId": sid}})
    elif method == "session/prompt":
        text = " ".join(b.get("text", "") for b in params.get("prompt", []))
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": params.get("sessionId", "acp-resume-sid-1"),
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": f"[MockResume] Odpowiedź: {text}"},
                },
            },
        })
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
"#;
    std::fs::write(&script_path, script).unwrap();

    let app = tauri::test::mock_app();
    let backend = AppBackend::with_paths(
        Some(state_path.clone()),
        Some(vault_dir.clone()),
        Some(docs_dir),
    );
    let code_mode = CodeModeRuntime::from_persisted(
        Some(state_path.clone()),
        crate::paths::PersistedCodeModeState {
            code_projects: vec![crate::paths::PersistedCodeProject {
                id: "projekt-zolw".to_owned(),
                name: "Projekt Żółw".to_owned(),
                root_path: repo_dir.to_string_lossy().into_owned(),
                added_at: "2026-12-20T00:00:00Z".to_owned(),
            }],
        },
    );
    let acp_rt = AcpAgentsRuntime::with_paths(Some(state_path), None, None);
    acp_rt
        .manage_custom_agents(
            "add",
            Some("mock-resume".to_owned()),
            Some("MockResume".to_owned()),
            Some("python3".to_owned()),
            Some(vec![
                script_path.to_string_lossy().into_owned(),
                log_path.to_string_lossy().into_owned(),
            ]),
        )
        .expect("register mock-resume");
    app.manage(Mutex::new(backend));
    app.manage(code_mode);
    app.manage(acp_rt);
    let handle = app.handle().clone();

    // 1. Start ACP conversation; verify canonical AI/thread-- path (not AI/acp--).
    let started = host_chat_start(
        &handle,
        &json!({
            "text": "Pierwsza tura: sprawdź żółwia",
            "partner": "acp:mock-resume",
            "project": "Projekt Żółw",
            "notesAccess": false
        }),
    )
    .expect("host_chat_start");
    let first_sid = started["sessionId"].as_str().unwrap().to_owned();
    let thread_id = started["thread"]["id"].as_str().unwrap().to_owned();
    let canonical = saved_thread_path(&thread_id);
    assert_eq!(started["path"], canonical);
    assert_eq!(started["threadPath"], canonical);

    wait_for("turn 1 mirrored into saved thread", || {
        let acp = handle.state::<AcpAgentsRuntime>();
        let poll = acp.session_poll_by_id(&first_sid)?;
        if poll.status != "ready" {
            return None;
        }
        let _ = mirror_acp_session(&handle, &first_sid);
        let saved = load_saved_threads(&handle)
            .into_iter()
            .find(|t| t.id == thread_id)?;
        (saved.messages.len() >= 2).then_some(())
    });

    // Watching canonical path while ACP session is live returns live detail with canonical path.
    let live_while_running = host_chat_live(&handle, Some(&canonical));
    assert_eq!(live_while_running["chats"][0]["path"], canonical);
    assert_eq!(live_while_running["detail"]["path"], canonical);

    // 2. Stop live ACP session and clear its link (simulating desktop restart).
    {
        let acp = handle.state::<AcpAgentsRuntime>();
        let _ = acp.stop_session_sync(&first_sid);
    }
    unregister_acp_thread_link(&handle, &first_sid);

    // Saved thread keeps the EXACT same canonical path and preserves partner metadata!
    let live_after_stop = host_chat_live(&handle, Some(&canonical));
    let stopped_entry = live_after_stop["chats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["path"] == canonical)
        .expect("saved thread listed under canonical path after stop");
    assert_eq!(stopped_entry["partner"], "acp:mock-resume");

    // 3. `host_chat_send` on the stopped ACP thread MUST resume/restart via ACP (NOT built-in AI/stub)!
    let resumed = host_chat_send(
        &handle,
        &json!({
            "path": canonical,
            "text": "Druga tura: zażółć gęślą jaźń"
        }),
    )
    .expect("host_chat_send resumes stopped ACP thread");
    assert_eq!(resumed["path"], canonical);
    let second_sid = resumed["sessionId"]
        .as_str()
        .expect("host_chat_send must spawn/resume ACP session")
        .to_owned();
    assert_ne!(second_sid, first_sid);

    wait_for("turn 2 completes on resumed ACP session", || {
        let acp = handle.state::<AcpAgentsRuntime>();
        let poll = acp.session_poll_by_id(&second_sid)?;
        if poll.status != "ready" {
            return None;
        }
        let _ = mirror_acp_session(&handle, &second_sid);
        let saved = load_saved_threads(&handle)
            .into_iter()
            .find(|t| t.id == thread_id)?;
        (saved.messages.len() >= 4).then_some(())
    });

    // 4. `host_chat_read` via BOTH canonical `AI/thread--` AND live `AI/acp--` returns
    //    FULL merged history (turn 1 + turn 2, 4 messages, no lost turns, canonical path).
    for query_path in [canonical.as_str(), acp_session_path(&second_sid).as_str()] {
        let read = host_chat_read(&handle, &json!({ "path": query_path }))
            .expect("host_chat_read merged history");
        assert_eq!(read["path"], canonical);
        let text = read["text"].as_str().unwrap();
        assert!(
            text.contains("Pierwsza tura: sprawdź żółwia")
                && text.contains("Druga tura: zażółć gęślą jaźń")
                && text.contains("[MockResume] Odpowiedź:"),
            "expected full merged history for {query_path}, got:\n{text}"
        );
        let msgs = read["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 4, "expected 4 merged messages: {msgs:?}");
    }

    // 5. `host_chat_rename` updates the title shown in `host_chat_live` without changing path.
    let renamed = host_chat_rename(
        &handle,
        &json!({ "path": canonical, "title": "Żółty tytuł wątku" }),
    )
    .expect("host_chat_rename");
    assert_eq!(renamed["path"], canonical);
    assert_eq!(renamed["title"], "Żółty tytuł wątku");
    let live_renamed = host_chat_live(&handle, None);
    let entry = live_renamed["chats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["path"] == canonical)
        .expect("renamed thread present");
    assert_eq!(entry["name"], "Żółty tytuł wątku");

    // 6. `host_chat_delete` stops the live ACP session AND removes the thread.
    let deleted =
        host_chat_delete(&handle, &json!({ "path": canonical })).expect("host_chat_delete");
    assert_eq!(deleted["deleted"], true);
    assert_eq!(deleted["path"], canonical);
    {
        let acp = handle.state::<AcpAgentsRuntime>();
        let snap = acp.session_live_by_id(&second_sid);
        assert!(
            snap.is_none() || snap.as_ref().is_some_and(|s| s.status == "stopped"),
            "live ACP session must be stopped when thread is deleted: {snap:?}"
        );
    }
    assert!(
        load_saved_threads(&handle)
            .iter()
            .all(|t| t.id != thread_id),
        "deleted thread must be gone from saved threads"
    );
}
