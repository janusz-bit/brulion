use std::collections::BTreeMap;
use std::fs;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use brulion_acp::{CODE_META_KEY, CodeSession, project_slug};
use brulion_qtjson::{Value as QtValue, parse as parse_qtjson};
use tauri::Manager;

use crate::acp_agents::dto::{AcpMessageDto, LocalAcpSessionStartSpec};
use crate::acp_agents::runtime::AcpAgentsRuntime;
#[cfg(unix)]
use crate::acp_agents::session_worker::mentioned_file_blocks;
use crate::acp_agents::session_worker::{
    apply_bool_config, build_open_turn_input, build_prompt_turn_input,
};
use crate::acp_agents::share::{build_remote_session_meta, write_vault_config_atomic_if_changed};
use crate::backend::AppBackend;

#[test]
fn turn_input_resume_initial_config_and_first_prompt_context_handoff() {
    let mut init_cfg = BTreeMap::new();
    init_cfg.insert("model".to_owned(), "gemini-2.5-pro".to_owned());
    init_cfg.insert("  ".to_owned(), "ignored".to_owned());
    let open = build_open_turn_input("/repo", &[], Some("  sess_resume_1  "), &init_cfg);
    assert_eq!(open.resume, "sess_resume_1");
    assert_eq!(
        open.config.get("model"),
        Some(&QtValue::from("gemini-2.5-pro"))
    );
    assert_eq!(open.config.len(), 1);

    // While opening (`session_already_open == false`), prefix goes ONLY in first_prompt.
    let before_open = build_prompt_turn_input(
        "/repo",
        &[],
        false,
        false,
        Some("sess_resume_1"),
        Some("Handoff: zażółć gęślą jaźń"),
        &init_cfg,
        "t1",
        "User prompt",
        &[],
        Vec::new(),
        Some("plan"),
    );
    assert_eq!(before_open.resume, "sess_resume_1");
    assert_eq!(before_open.first_prompt.len(), 2);
    assert_eq!(
        before_open.first_prompt[0].text,
        "Handoff: zażółć gęślą jaźń"
    );
    assert_eq!(before_open.first_prompt[1].text, "User prompt");
    assert_eq!(before_open.prompt.len(), 1);
    assert_eq!(before_open.prompt[0].text, "User prompt");
    assert_eq!(before_open.config.get("mode"), Some(&QtValue::from("plan")));

    // After open on a fresh session, wire prompt carries prefix so Client::send_prompt sends it.
    let after_open_fresh = build_prompt_turn_input(
        "/repo",
        &[],
        true,
        false,
        Some("sess_ignored"),
        Some("Handoff: zażółć gęślą jaźń"),
        &BTreeMap::new(),
        "t2",
        "User prompt",
        &[],
        Vec::new(),
        None,
    );
    assert!(after_open_fresh.resume.is_empty());
    assert_eq!(after_open_fresh.prompt.len(), 2);
    assert_eq!(
        after_open_fresh.prompt[0].text,
        "Handoff: zażółć gęślą jaźń"
    );
    assert_eq!(after_open_fresh.prompt[1].text, "User prompt");

    // After open on a resumed session, wire prompt stays clean (history already lives in session).
    let after_open_resumed = build_prompt_turn_input(
        "/repo",
        &[],
        true,
        true,
        Some("sess_resume_1"),
        Some("Handoff ignored on resumed"),
        &BTreeMap::new(),
        "t3",
        "Follow up",
        &[],
        Vec::new(),
        None,
    );
    assert_eq!(after_open_resumed.prompt.len(), 1);
    assert_eq!(after_open_resumed.prompt[0].text, "Follow up");

    // Boolean options preserved across restarts merge as QtValue::Bool without overwriting strings.
    let mut cfg = open.config.clone();
    let mut bools = BTreeMap::new();
    bools.insert("thinking".to_owned(), true);
    bools.insert("auto_approve".to_owned(), false);
    bools.insert("model".to_owned(), true); // must not clobber string "model"
    bools.insert("  ".to_owned(), true); // ignored blank key
    apply_bool_config(&mut cfg, &bools);
    assert_eq!(cfg.get("thinking"), Some(&QtValue::Bool(true)));
    assert_eq!(cfg.get("auto_approve"), Some(&QtValue::Bool(false)));
    assert_eq!(cfg.get("model"), Some(&QtValue::from("gemini-2.5-pro")));
    assert!(!cfg.contains_key("  "));
}

#[cfg(unix)]
#[test]
fn a_prompt_links_the_project_files_it_names() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("mój projekt");
    fs::create_dir_all(folder.join("docs")).unwrap();
    fs::write(folder.join("docs/żółw a.md"), "x").unwrap();
    let folder = folder.to_string_lossy().into_owned();

    let prompt = "Popraw @\"docs/żółw a.md\" i @docs/brak.md";
    let links = mentioned_file_blocks(&folder, prompt);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].name, "żółw a.md");
    assert!(
        links[0]
            .uri
            .ends_with("/m%C3%B3j%20projekt/docs/%C5%BC%C3%B3%C5%82w%20a.md"),
        "{}",
        links[0].uri
    );

    let input = build_prompt_turn_input(
        &folder,
        &[],
        true,
        true,
        None,
        None,
        &BTreeMap::new(),
        "t1",
        prompt,
        &[],
        links.clone(),
        None,
    );
    assert_eq!(input.prompt[0].text, prompt);
    assert_eq!(input.prompt[1..], links[..]);
    assert_eq!(input.first_prompt, input.prompt);
}

#[cfg(unix)]
#[test]
fn live_session_option_queue_steer_resume_handoff_and_notes_access_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().join("repo");
    fs::create_dir_all(&cwd).unwrap();
    let log_path = dir.path().join("wire.jsonl");
    let release_path = dir.path().join("release");
    let script_path = dir.path().join("mock-acp.py");

    let script = r#"import json, os, sys, threading, time

log_path = sys.argv[1]
release_path = sys.argv[2]
lock = threading.Lock()
state = {"model": "alpha", "effort": "low", "cancelled": False}

def log(obj):
    with lock:
        with open(log_path, "a", encoding="utf-8") as f:
            f.write(json.dumps(obj, ensure_ascii=False) + "\n")

def send(obj):
    with lock:
        sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
        sys.stdout.flush()

def config_options():
    return [
        {
            "id": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": state["model"],
            "options": [
                {"value": "alpha", "name": "Alpha"},
                {"value": "beta", "name": "Beta"},
            ],
        },
        {
            "id": "effort",
            "name": "Effort",
            "category": "thought_level",
            "type": "select",
            "currentValue": state["effort"],
            "options": [
                {"value": "low", "name": "Low"},
                {"value": "high", "name": "High"},
            ],
        },
    ]

def handle_prompt(req_id, params):
    text = " ".join(b.get("text", "") for b in params.get("prompt", []))
    send({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": {
            "sessionId": params.get("sessionId", "s1"),
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": f"ACK:{text}"}},
        },
    })
    if "HOLD" in text:
        deadline = time.time() + 10.0
        while time.time() < deadline and not state["cancelled"] and not os.path.exists(release_path):
            time.sleep(0.02)
        stop = "cancelled" if state["cancelled"] else "end_turn"
        state["cancelled"] = False
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": stop}})
    else:
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})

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
                "agentInfo": {"name": "Mock ACP", "version": "1.0.0"},
                "agentCapabilities": {"loadSession": True, "sessionCapabilities": {"resume": {}}},
            },
        })
    elif method == "session/new":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"sessionId": "acp_fresh_żółć", "configOptions": config_options()},
        })
    elif method == "session/resume":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"sessionId": params.get("sessionId", "res_123"), "configOptions": config_options()},
        })
    elif method == "session/set_config_option":
        cid = params.get("configId")
        val = params.get("value")
        if cid in state and isinstance(val, str):
            state[cid] = val
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"configOptions": config_options()},
        })
    elif method == "session/prompt":
        state["cancelled"] = False
        threading.Thread(target=handle_prompt, args=(req_id, params), daemon=True).start()
    elif method == "session/cancel":
        state["cancelled"] = True
"#;
    fs::write(&script_path, script).unwrap();

    let state_path = dir.path().join("shell-state.json");
    let runtime = AcpAgentsRuntime::with_paths(Some(state_path), None, None);
    let app = tauri::test::mock_app();
    app.manage(Mutex::new(AppBackend::default()));

    let wait_until = |pred: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if pred() {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        false
    };

    // 1. Fresh session with notes_access=false, initial_config, and first_prompt_context handoff.
    let mut initial_config = BTreeMap::new();
    initial_config.insert("model".to_owned(), "beta".to_owned());
    let started = runtime
        .start_session_for_thread(
            app.handle(),
            LocalAcpSessionStartSpec {
                agent_id: "mock-fresh".to_owned(),
                working_dir: cwd.to_string_lossy().into_owned(),
                custom_command: Some("python3".to_owned()),
                custom_args: Some(vec![
                    script_path.to_string_lossy().into_owned(),
                    log_path.to_string_lossy().into_owned(),
                    release_path.to_string_lossy().into_owned(),
                ]),
                notes_access: false,
                first_prompt_context: Some("Kontekst: zażółć gęślą jaźń".to_owned()),
                initial_config,
                ..LocalAcpSessionStartSpec::default()
            },
        )
        .expect("start fresh session");

    assert!(!started.notes_access);
    assert_eq!(
        runtime.session_notes_access(&started.session_id),
        Some(false)
    );
    assert!(wait_until(&|| {
        runtime
            .session_acp_session_id(&started.session_id)
            .as_deref()
            == Some("acp_fresh_żółć")
            && runtime
                .session_poll_by_id(&started.session_id)
                .is_some_and(|p| p.status == "ready" && p.session_info.is_some())
    }));

    // Verify initial_config applied model=beta and no vault MCP server was attached.
    let poll_ready = runtime.session_poll_by_id(&started.session_id).unwrap();
    assert!(!poll_ready.notes_access);
    let model_opt = poll_ready
        .session_info
        .as_ref()
        .unwrap()
        .options
        .iter()
        .find(|o| o.id == "model")
        .unwrap();
    assert_eq!(model_opt.current_value, serde_json::json!("beta"));

    // Switch effort option via session_set_option_sync.
    let updated_info = runtime
        .session_set_option_sync(&started.session_id, "effort".to_owned(), "high".to_owned())
        .expect("set option");
    assert!(updated_info.is_some());
    assert!(wait_until(&|| {
        runtime
            .session_poll_by_id(&started.session_id)
            .and_then(|p| p.session_info)
            .and_then(|info| info.options.into_iter().find(|o| o.id == "effort"))
            .is_some_and(|o| o.current_value == serde_json::json!("high"))
    }));

    // First prompt carries handoff context on wire, while UI transcript stays clean.
    runtime
        .session_send_with_mode(&started.session_id, "HOLD first".to_owned(), "prompt")
        .expect("send first prompt");
    assert!(wait_until(&|| {
        runtime
            .session_poll_by_id(&started.session_id)
            .is_some_and(|p| p.status == "working")
    }));
    let working_poll = runtime.session_poll_by_id(&started.session_id).unwrap();
    assert_eq!(
        working_poll.messages.first().map(|m| m.text.as_str()),
        Some("HOLD first")
    );

    // Queue a prompt while turn 1 is in flight.
    let queued = runtime
        .session_queue_sync(&started.session_id, "queued-next".to_owned(), false)
        .expect("queue prompt");
    assert!(queued.ok);
    assert_eq!(queued.queued_prompts, vec!["queued-next"]);
    assert!(!queued.queue_held);

    // Cancel holds the queue; session_resume_queue_sync releases and runs queued-next.
    assert!(runtime.session_cancel(&started.session_id).expect("cancel"));
    let held_poll = runtime.session_poll_by_id(&started.session_id).unwrap();
    assert!(held_poll.queue_held);
    assert_eq!(held_poll.queued_prompts, vec!["queued-next"]);
    assert!(
        runtime
            .session_resume_queue_sync(&started.session_id)
            .expect("resume queue")
    );
    assert!(wait_until(&|| {
        runtime
            .session_poll_by_id(&started.session_id)
            .is_some_and(|p| {
                p.queued_prompts.is_empty()
                    && !p.queue_held
                    && p.messages.iter().any(|m| m.text == "queued-next")
            })
    }));

    // Steer while a HOLD prompt is running cancels it and dispatches the steer prompt.
    assert!(wait_until(&|| {
        runtime
            .session_poll_by_id(&started.session_id)
            .is_some_and(|p| p.status == "ready")
    }));
    runtime
        .session_send_with_mode(&started.session_id, "HOLD second".to_owned(), "prompt")
        .expect("send second HOLD");
    assert!(wait_until(&|| {
        runtime
            .session_poll_by_id(&started.session_id)
            .is_some_and(|p| p.status == "working")
    }));
    let steered = runtime
        .session_queue_sync(&started.session_id, "steer-now".to_owned(), true)
        .expect("steer prompt");
    assert!(steered.ok);
    assert!(wait_until(&|| {
        runtime
            .session_poll_by_id(&started.session_id)
            .is_some_and(|p| {
                p.messages.iter().any(|m| m.text == "steer-now")
                    && p.messages
                        .iter()
                        .any(|m| m.role == "assistant" && m.text.contains("ACK:steer-now"))
            })
    }));

    assert!(
        runtime
            .stop_session_sync(&started.session_id)
            .expect("stop")
    );
    assert!(
        !runtime
            .stop_session_sync(&started.session_id)
            .expect("stop again")
    );

    // Verify wire log: no brulion MCP server, handoff context sent ONLY on first prompt.
    let wire = fs::read_to_string(&log_path).expect("read wire log");
    let lines: Vec<serde_json::Value> = wire
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let new_req = lines
        .iter()
        .find(|v| v.get("method").and_then(|m| m.as_str()) == Some("session/new"))
        .expect("session/new request");
    assert_eq!(
        new_req["params"]["mcpServers"]
            .as_array()
            .map(|a| a.len())
            .unwrap_or(0),
        0
    );
    let prompt_reqs: Vec<&serde_json::Value> = lines
        .iter()
        .filter(|v| v.get("method").and_then(|m| m.as_str()) == Some("session/prompt"))
        .collect();
    assert!(prompt_reqs.len() >= 3);
    let first_wire_text = prompt_reqs[0]["params"]["prompt"].to_string();
    assert!(first_wire_text.contains("Kontekst: zażółć gęślą jaźń"));
    assert!(first_wire_text.contains("HOLD first"));
    let second_wire_text = prompt_reqs[1]["params"]["prompt"].to_string();
    assert!(!second_wire_text.contains("Kontekst: zażółć gęślą jaźń"));
    assert!(second_wire_text.contains("queued-next"));

    // 2. Verify resume_acp_session_id sends session/resume over the wire.
    let log_resume = dir.path().join("wire-resume.jsonl");
    let resumed = runtime
        .start_session_for_thread(
            app.handle(),
            LocalAcpSessionStartSpec {
                agent_id: "mock-resume".to_owned(),
                working_dir: cwd.to_string_lossy().into_owned(),
                custom_command: Some("python3".to_owned()),
                custom_args: Some(vec![
                    script_path.to_string_lossy().into_owned(),
                    log_resume.to_string_lossy().into_owned(),
                    release_path.to_string_lossy().into_owned(),
                ]),
                notes_access: false,
                resume_acp_session_id: Some("res_123".to_owned()),
                ..LocalAcpSessionStartSpec::default()
            },
        )
        .expect("start resumed session");
    assert!(wait_until(&|| {
        runtime
            .session_acp_session_id(&resumed.session_id)
            .as_deref()
            == Some("res_123")
    }));
    let resume_wire = fs::read_to_string(&log_resume).expect("read resume wire log");
    assert!(resume_wire.contains("\"session/resume\""));
    assert!(resume_wire.contains("\"res_123\""));
    assert!(
        runtime
            .stop_session_sync(&resumed.session_id)
            .expect("stop resumed")
    );
}

#[test]
fn remote_session_meta_carries_code_project_worktree_branch_and_notes_access() {
    // 1. Code project with worktree + branch and notes_access=false
    let meta = build_remote_session_meta(
        "Spiżarnia",
        "/srv/worktrees/spizarnia/feat-zolw",
        "brulion/feat-zolw",
        false,
    );
    assert_eq!(meta.value("brulion/notes"), &QtValue::Bool(false));
    let code = CodeSession::from_json(meta.value(CODE_META_KEY)).expect("brulion/code present");
    assert_eq!(code.project, project_slug("Spiżarnia"));
    assert_eq!(code.worktree, "/srv/worktrees/spizarnia/feat-zolw");
    assert_eq!(code.branch, "brulion/feat-zolw");

    // 2. Code project with notes_access=true keeps both brulion/code and brulion/notes=true
    let meta_with_notes = build_remote_session_meta("brulion", "", "main", true);
    assert_eq!(meta_with_notes.value("brulion/notes"), &QtValue::Bool(true));
    let code2 = CodeSession::from_json(meta_with_notes.value(CODE_META_KEY)).expect("code");
    assert_eq!(code2.project, "brulion");
    assert!(code2.worktree.is_empty());
    assert_eq!(code2.branch, "main");

    // 3. Scratch project encodes SCRATCH_PROJECT with valid thread name
    let scratch = build_remote_session_meta("scratch", "/tmp/scratch/2026-12-20-test", "", false);
    let code_scratch = CodeSession::from_json(scratch.value(CODE_META_KEY)).expect("scratch code");
    assert!(code_scratch.is_scratch());
    assert_eq!(code_scratch.thread, "2026-12-20-test");

    // 4. Notes labels omit brulion/code while preserving explicit notes_access
    for label in ["", "Notes", "Notatki", "Notizen"] {
        let notes_meta = build_remote_session_meta(label, "", "", true);
        assert!(!notes_meta.contains_key(CODE_META_KEY), "label={label}");
        assert_eq!(notes_meta.value("brulion/notes"), &QtValue::Bool(true));
    }
}

#[test]
fn write_vault_config_atomic_skips_unchanged_and_replaces_when_changed() {
    let dir = tempfile::tempdir().unwrap();
    let cfg_dir = dir.path().join(".brulion");
    fs::create_dir_all(&cfg_dir).unwrap();
    let cfg_path = cfg_dir.join("config.json");
    let initial = br#"{"language": "pl"}"#;
    fs::write(&cfg_path, initial).unwrap();
    let QtValue::Object(obj) = parse_qtjson(initial).unwrap() else {
        panic!("expected object");
    };

    // Unchanged object must not rewrite the file (exact bytes remain intact, no temp files).
    write_vault_config_atomic_if_changed(&cfg_path, &obj, initial, &obj);
    assert_eq!(fs::read(&cfg_path).unwrap(), initial);

    // Changed object atomically writes new content and leaves no .brulion-tmp-* leftovers.
    let mut updated = obj.clone();
    updated.insert("theme", QtValue::from("dark"));
    write_vault_config_atomic_if_changed(&cfg_path, &obj, initial, &updated);
    let written = fs::read(&cfg_path).unwrap();
    let QtValue::Object(parsed) = parse_qtjson(&written).unwrap() else {
        panic!("expected object");
    };
    assert_eq!(parsed.value("theme").to_qstring(), "dark");
    let leftovers: Vec<_> = fs::read_dir(&cfg_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".brulion-tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "temp file leaked: {leftovers:?}");
}

#[test]
fn keep_conversations_on_exit_ends_partial_answers_and_flushes_waiting_prompts() {
    let dir = tempfile::tempdir().unwrap();
    let vault_a = dir.path().join("vault-a");
    let vault_b = dir.path().join("vault-b");
    fs::create_dir_all(&vault_a).unwrap();
    fs::create_dir_all(&vault_b).unwrap();

    let backend = AppBackend::with_shell_config(
        Arc::new(brulion_vault::StdFs::new()),
        Arc::new(crate::backend::SystemHostClock::new()),
        brulion_app_shell::ShellConfig {
            platform: brulion_app_shell::PlatformKind::Linux,
            language: brulion_app_shell::UiLanguage::Pl,
            vault_path: Some(vault_a.to_string_lossy().into_owned()),
            ..brulion_app_shell::ShellConfig::default()
        },
        None,
    );
    let runtime = AcpAgentsRuntime::with_paths(None, None, None);
    let app = tauri::test::mock_app();
    app.manage(Mutex::new(backend));
    app.manage(runtime);
    let handle = app.handle().clone();

    // Create thread in vault A, link a live session with streaming partial + queued prompts.
    let created = {
        let state = handle.state::<Mutex<AppBackend>>();
        let mut b = state.lock().unwrap();
        b.dispatch(
            "agents.recordTurn",
            serde_json::json!({
                "threadId": "exit-thread-1",
                "userMessage": "Start wątku",
            }),
        )
        .unwrap()
    };
    let thread_id = created["thread"]["id"].as_str().unwrap().to_owned();
    let session_id = "acp_exit_test_1";
    crate::remote_threads::register_test_acp_link(&handle, session_id, &thread_id);
    handle.state::<AcpAgentsRuntime>().insert_test_session(
        session_id,
        "working",
        "",
        vec![AcpMessageDto {
            id: "m_stream".to_owned(),
            role: "assistant".to_owned(),
            text: "Częściowa odpowiedź — żółć".to_owned(),
            thoughts: None,
            status: Some("streaming".to_owned()),
            turn_id: Some("t1".to_owned()),
            timestamp_ms: 1_700_000_010_000,
        }],
        vec![
            "Pierwsza w kolejce — ąćęłńóśźż".to_owned(),
            "Druga w kolejce".to_owned(),
        ],
        None,
    );

    // Switch to vault B before quitting.
    {
        let state = handle.state::<Mutex<AppBackend>>();
        let mut b = state.lock().unwrap();
        b.dispatch(
            "vault.open",
            serde_json::json!({ "path": vault_b.to_string_lossy() }),
        )
        .unwrap();
    }

    handle
        .state::<AcpAgentsRuntime>()
        .keep_conversations_on_exit(&handle);

    // Snapshot was finalized (queue drained, streaming marked done).
    let poll = handle
        .state::<AcpAgentsRuntime>()
        .session_poll_by_id(session_id)
        .unwrap();
    assert!(poll.queued_prompts.is_empty());
    assert!(
        poll.messages
            .iter()
            .all(|m| m.status.as_deref() != Some("streaming"))
    );

    // Reload vault A in a fresh backend and verify all messages persisted in order.
    let mut fresh = AppBackend::with_shell_config(
        Arc::new(brulion_vault::StdFs::new()),
        Arc::new(crate::backend::SystemHostClock::new()),
        brulion_app_shell::ShellConfig {
            platform: brulion_app_shell::PlatformKind::Linux,
            language: brulion_app_shell::UiLanguage::Pl,
            vault_path: Some(vault_a.to_string_lossy().into_owned()),
            ..brulion_app_shell::ShellConfig::default()
        },
        None,
    );
    let list = fresh
        .dispatch("agents.list", serde_json::json!({}))
        .unwrap();
    let threads: Vec<brulion_app_shell::AgentThread> =
        serde_json::from_value(list["threads"].clone()).unwrap();
    assert_eq!(threads.len(), 1);
    let texts: Vec<&str> = threads[0]
        .messages
        .iter()
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(
        texts,
        vec![
            "Start wątku",
            "Częściowa odpowiedź — żółć",
            "Pierwsza w kolejce — ąćęłńóśźż",
            "Druga w kolejce",
        ]
    );
}

#[test]
fn p3_fault1_external_permission_answer_emits_tool_approval_resolved_event() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let finish_file = tmp.path().join("finish_turn");
    let script_path = tmp.path().join("perm_agent.py");
    let script = r#"import json, os, sys, threading, time
finish_file = sys.argv[1]
lock = threading.Lock()
def send(msg):
    with lock:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", **msg}, ensure_ascii=False) + "\n")
        sys.stdout.flush()
answered = threading.Event()
def run_turn(req_id):
    send({
        "id": 9001,
        "method": "session/request_permission",
        "params": {
            "sessionId": "perm-s1",
            "toolCall": {
                "toolCallId": "tc-1",
                "title": "Uruchom test: zażółć gęślą jaźń",
                "kind": "command",
            },
            "options": [
                {"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"},
                {"optionId": "reject_once", "name": "Reject", "kind": "reject_once"},
            ],
        },
    })
    answered.wait(timeout=5.0)
    while not os.path.exists(finish_file):
        time.sleep(0.01)
    send({"id": req_id, "result": {"stopReason": "end_turn"}})
for line in sys.stdin:
    req = json.loads(line)
    req_id, method = req.get("id"), req.get("method", "")
    if req_id == 9001 and "result" in req:
        answered.set()
        continue
    if method == "initialize":
        send({"id": req_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "Perm", "version": "1.0"}, "agentCapabilities": {}}})
    elif method == "session/new":
        send({"id": req_id, "result": {"sessionId": "perm-s1"}})
    elif method == "session/prompt":
        threading.Thread(target=run_turn, args=(req_id,), daemon=True).start()
"#;
    std::fs::write(&script_path, script).unwrap();

    let runtime = AcpAgentsRuntime::with_paths(Some(tmp.path().join("state.json")), None, None);
    runtime
        .manage_custom_agents(
            "add",
            Some("perm-agent".to_owned()),
            Some("Perm Agent".to_owned()),
            Some("python3".to_owned()),
            Some(vec![
                script_path.to_string_lossy().into_owned(),
                finish_file.to_string_lossy().into_owned(),
            ]),
        )
        .expect("register perm agent");

    let app = tauri::test::mock_app();
    app.manage(Mutex::new(AppBackend::default()));
    let started = runtime
        .start_session_for_thread(
            app.handle(),
            LocalAcpSessionStartSpec {
                agent_id: "perm-agent".to_owned(),
                working_dir: tmp.path().to_string_lossy().into_owned(),
                project: String::new(),
                branch: String::new(),
                notes_access: false,
                resume_acp_session_id: None,
                first_prompt_context: None,
                initial_config: BTreeMap::new(),
                initial_bool_config: BTreeMap::new(),
                target_device_id: None,
                custom_command: None,
                custom_args: None,
                ..LocalAcpSessionStartSpec::default()
            },
        )
        .expect("start session");

    runtime
        .session_send_with_mode(&started.session_id, "Sprawdź ąćęłńóśźż".to_owned(), "")
        .expect("send prompt");

    let deadline = Instant::now() + Duration::from_secs(5);
    let perm_id = loop {
        if let Some(p) = runtime
            .session_poll_by_id(&started.session_id)
            .and_then(|poll| poll.pending_approvals.into_iter().next())
        {
            break p.request_id;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for permission"
        );
        thread::sleep(Duration::from_millis(15));
    };

    // External answer (phone / CLI path via session_answer_by_option) while turn is still running.
    assert!(
        runtime
            .session_answer_by_option(&started.session_id, "allow")
            .expect("answer permission")
    );

    let poll = runtime
        .session_poll_by_id(&started.session_id)
        .expect("poll after answer");
    assert!(poll.pending_approvals.is_empty());
    assert_eq!(poll.status, "working");
    assert!(
        poll.events.iter().any(|ev| {
            ev.kind == "toolApprovalResolved"
                && ev.status.as_deref() == Some("working")
                && ev
                    .approval
                    .as_ref()
                    .is_some_and(|a| a.request_id == perm_id)
        }),
        "expected toolApprovalResolved event for {perm_id}, got: {:?}",
        poll.events
            .iter()
            .map(|e| (
                &e.kind,
                &e.status,
                e.approval.as_ref().map(|a| &a.request_id)
            ))
            .collect::<Vec<_>>()
    );

    std::fs::write(&finish_file, "").unwrap();
    let _ = runtime.stop_session_sync(&started.session_id);
}

#[test]
fn p3_fault3_prompt_sent_while_turn_running_joins_queue_instead_of_refusing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let finish_file = tmp.path().join("finish_hold");
    let script_path = tmp.path().join("hold_agent.py");
    let script = r#"import json, os, sys, threading, time
finish_file = sys.argv[1]
lock = threading.Lock()
def send(msg):
    with lock:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", **msg}, ensure_ascii=False) + "\n")
        sys.stdout.flush()
def say(text):
    send({"method": "session/update", "params": {"sessionId": "hold-s1", "update": {
        "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})
def hold(req_id):
    while not os.path.exists(finish_file):
        time.sleep(0.01)
    say("DONE-1")
    send({"id": req_id, "result": {"stopReason": "end_turn"}})
for line in sys.stdin:
    req = json.loads(line)
    req_id, method, params = req.get("id"), req.get("method", ""), req.get("params") or {}
    if method == "initialize":
        send({"id": req_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "Hold", "version": "1.0"}, "agentCapabilities": {}}})
    elif method == "session/new":
        send({"id": req_id, "result": {"sessionId": "hold-s1"}})
    elif method == "session/prompt":
        text = params["prompt"][-1]["text"]
        if text.startswith("HOLD"):
            threading.Thread(target=hold, args=(req_id,), daemon=True).start()
        else:
            say("ACK:" + text)
            send({"id": req_id, "result": {"stopReason": "end_turn"}})
"#;
    std::fs::write(&script_path, script).unwrap();

    let runtime = AcpAgentsRuntime::with_paths(Some(tmp.path().join("state.json")), None, None);
    runtime
        .manage_custom_agents(
            "add",
            Some("hold-agent".to_owned()),
            Some("Hold Agent".to_owned()),
            Some("python3".to_owned()),
            Some(vec![
                script_path.to_string_lossy().into_owned(),
                finish_file.to_string_lossy().into_owned(),
            ]),
        )
        .expect("register hold agent");

    let app = tauri::test::mock_app();
    app.manage(Mutex::new(AppBackend::default()));
    let started = runtime
        .start_session_for_thread(
            app.handle(),
            LocalAcpSessionStartSpec {
                agent_id: "hold-agent".to_owned(),
                working_dir: tmp.path().to_string_lossy().into_owned(),
                project: String::new(),
                branch: String::new(),
                notes_access: false,
                resume_acp_session_id: None,
                first_prompt_context: None,
                initial_config: BTreeMap::new(),
                initial_bool_config: BTreeMap::new(),
                target_device_id: None,
                custom_command: None,
                custom_args: None,
                ..LocalAcpSessionStartSpec::default()
            },
        )
        .expect("start session");

    runtime
        .session_send_with_mode(&started.session_id, "HOLD pierwsza".to_owned(), "")
        .expect("start first turn");

    let followup = "Kolejna — zażółć gęślą jaźń";
    // Sending with default mode ("") while a turn is already running must join the queue
    // rather than failing with "A turn is already in progress in this ACP session".
    runtime
        .session_send_with_mode(&started.session_id, followup.to_owned(), "")
        .expect("follow-up must join the queue instead of refusing");

    let poll = runtime.session_poll_by_id(&started.session_id).unwrap();
    assert_eq!(poll.queued_prompts, vec![followup]);

    // Once turn 1 finishes, the queued follow-up runs and completes automatically.
    std::fs::write(&finish_file, "").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if runtime
            .session_poll_by_id(&started.session_id)
            .is_some_and(|p| {
                p.messages
                    .iter()
                    .any(|m| m.role == "assistant" && m.text.contains(&format!("ACK:{followup}")))
            })
        {
            let _ = runtime.stop_session_sync(&started.session_id);
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = runtime.stop_session_sync(&started.session_id);
    panic!("queued follow-up never completed after first turn ended");
}

#[test]
fn p3_fault4_exit_during_turn_end_does_not_lose_next_queued_prompt() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let finish_file = tmp.path().join("finish_turn1");
    let script_path = tmp.path().join("exit_race_agent.py");
    let script = r#"import json, os, sys, threading, time
finish_file = sys.argv[1]
lock = threading.Lock()
def send(msg):
    with lock:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", **msg}, ensure_ascii=False) + "\n")
        sys.stdout.flush()
def say(text):
    send({"method": "session/update", "params": {"sessionId": "race-s1", "update": {
        "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})
def hold(req_id):
    while not os.path.exists(finish_file):
        time.sleep(0.01)
    say("Koniec pierwszej")
    send({"id": req_id, "result": {"stopReason": "end_turn"}})
for line in sys.stdin:
    req = json.loads(line)
    req_id, method, params = req.get("id"), req.get("method", ""), req.get("params") or {}
    if method == "initialize":
        send({"id": req_id, "result": {"protocolVersion": 1, "agentInfo": {"name": "Race", "version": "1.0"}, "agentCapabilities": {}}})
    elif method == "session/new":
        send({"id": req_id, "result": {"sessionId": "race-s1"}})
    elif method == "session/prompt":
        text = params["prompt"][-1]["text"]
        if text.startswith("HOLD"):
            threading.Thread(target=hold, args=(req_id,), daemon=True).start()
        else:
            say("ACK:" + text)
            send({"id": req_id, "result": {"stopReason": "end_turn"}})
"#;
    std::fs::write(&script_path, script).unwrap();

    let runtime = AcpAgentsRuntime::with_paths(Some(tmp.path().join("state.json")), None, None);
    runtime
        .manage_custom_agents(
            "add",
            Some("race-agent".to_owned()),
            Some("Race Agent".to_owned()),
            Some("python3".to_owned()),
            Some(vec![
                script_path.to_string_lossy().into_owned(),
                finish_file.to_string_lossy().into_owned(),
            ]),
        )
        .expect("register race agent");

    let app = tauri::test::mock_app();
    app.manage(Mutex::new(AppBackend::default()));
    let started = runtime
        .start_session_for_thread(
            app.handle(),
            LocalAcpSessionStartSpec {
                agent_id: "race-agent".to_owned(),
                working_dir: tmp.path().to_string_lossy().into_owned(),
                project: String::new(),
                branch: String::new(),
                notes_access: false,
                resume_acp_session_id: None,
                first_prompt_context: None,
                initial_config: BTreeMap::new(),
                initial_bool_config: BTreeMap::new(),
                target_device_id: None,
                custom_command: None,
                custom_args: None,
                ..LocalAcpSessionStartSpec::default()
            },
        )
        .expect("start session");

    runtime
        .session_send_with_mode(&started.session_id, "HOLD pierwsza".to_owned(), "")
        .expect("start turn 1");
    let queued_text = "Wiadomość z kolejki — zażółć gęślą jaźń";
    runtime
        .session_queue_sync(&started.session_id, queued_text.to_owned(), false)
        .expect("queue second prompt");

    // Hold `stdin_writer` so the session worker blocks inside `start_prompt_turn` right after
    // `ClientEvent::Finished` takes `next_queued`, reproducing the exact app-exit window.
    let stdin_arc = runtime
        .session_stdin_writer(&started.session_id)
        .expect("stdin_writer");
    let stdin_guard = stdin_arc.lock().unwrap();

    std::fs::write(&finish_file, "").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if runtime
            .session_poll_by_id(&started.session_id)
            .is_some_and(|p| p.events.iter().any(|e| e.kind == "done"))
        {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    // Let the worker thread advance from emitting `done` into `next_queued` -> `start_prompt_turn`.
    thread::sleep(Duration::from_millis(80));

    // Simulate app exit right in that moment.
    runtime.end_conversation(&started.session_id);
    let poll_at_exit = runtime
        .session_poll_by_id(&started.session_id)
        .expect("poll at exit");
    let count_at_exit = poll_at_exit
        .messages
        .iter()
        .filter(|m| m.role == "user" && m.text == queued_text)
        .count();
    drop(stdin_guard);
    thread::sleep(Duration::from_millis(60));
    let poll_after_unblock = runtime
        .session_poll_by_id(&started.session_id)
        .expect("poll after unblock");
    let count_after = poll_after_unblock
        .messages
        .iter()
        .filter(|m| m.role == "user" && m.text == queued_text)
        .count();
    let _ = runtime.stop_session_sync(&started.session_id);

    assert_eq!(
        count_at_exit, 1,
        "queued prompt must be preserved in messages when app exits at turn-end (not lost in neither place); messages={:?}, queued={:?}",
        poll_at_exit.messages, poll_at_exit.queued_prompts
    );
    assert_eq!(
        count_after, 1,
        "queued prompt must not be duplicated after unblock; messages={:?}",
        poll_after_unblock.messages
    );
}
