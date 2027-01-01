use super::*;

/// An app with one project and an agent that writes half an answer to "DŁUGO …" and then waits:
/// for `session/cancel`, for the file `end` (it writes the rest) or for `die` (it is gone).
/// Any other message is answered at once. Another agent, "drugi", is the same.
struct HalfAnswerStage {
    dir: tempfile::TempDir,
    handle: AppHandle<tauri::test::MockRuntime>,
    thread_id: String,
    session_id: String,
    _app: tauri::App<tauri::test::MockRuntime>,
}

const HALF_ANSWER_AGENT: &str = r#"import json, os, sys, threading, time
folder = sys.argv[1]
lock = threading.Lock()
def send(msg):
    with lock:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", **msg}, ensure_ascii=False) + "\n")
        sys.stdout.flush()
def say(sid, text):
    send({"method": "session/update", "params": {"sessionId": sid, "update": {
        "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})
cancelled = threading.Event()
def half(req_id, sid):
    say(sid, "Połowa")
    while not cancelled.is_set():
        if os.path.exists(os.path.join(folder, "die")):
            os._exit(1)
        if os.path.exists(os.path.join(folder, "fail")):
            send({"id": req_id, "error": {"code": -32603, "message": "Limit"}})
            return
        if os.path.exists(os.path.join(folder, "end")):
            say(sid, " i reszta.")
            send({"id": req_id, "result": {"stopReason": "end_turn"}})
            return
        time.sleep(0.01)
    send({"id": req_id, "result": {"stopReason": "cancelled"}})
for line in sys.stdin:
    req = json.loads(line)
    req_id, method, params = req.get("id"), req.get("method", ""), req.get("params") or {}
    if method == "initialize":
        send({"id": req_id, "result": {"protocolVersion": 1,
            "agentInfo": {"name": "Pół", "version": "1.0"}, "agentCapabilities": {}}})
    elif method == "session/new" and os.path.exists(os.path.join(folder, "signed-out")):
        time.sleep(4.5)
        send({"id": req_id, "error": {"code": -32000, "message": "Authentication required"}})
    elif method == "session/new":
        send({"id": req_id, "result": {"sessionId": "pol-1"}})
    elif method == "session/cancel":
        cancelled.set()
    elif method == "session/prompt":
        text = params["prompt"][-1]["text"]
        cancelled.clear()
        if text.startswith("DŁUGO"):
            threading.Thread(target=half, args=(req_id, "pol-1"), daemon=True).start()
        else:
            say("pol-1", "Odpowiedź: " + text)
            send({"id": req_id, "result": {"stopReason": "end_turn"}})
"#;

impl HalfAnswerStage {
    /// The app with its thread, half an answer written in it.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let folder = |name: &str| {
            let path = dir.path().join(name);
            std::fs::create_dir_all(&path).unwrap();
            path
        };
        let (vault, docs, repo) = (folder("notatnik"), folder("docs"), folder("sklep"));
        folder("inny");
        let state_path = dir.path().join("state.json");
        let script = dir.path().join("agent.py");
        std::fs::write(&script, HALF_ANSWER_AGENT).unwrap();

        let app = tauri::test::mock_app();
        let acp = AcpAgentsRuntime::with_paths(Some(state_path.clone()), None, None);
        for (id, name) in [("pol", "Pół"), ("drugi", "Drugi")] {
            acp.manage_custom_agents(
                "add",
                Some(id.to_owned()),
                Some(name.to_owned()),
                Some("python3".to_owned()),
                Some(vec![
                    script.to_string_lossy().into_owned(),
                    dir.path().to_string_lossy().into_owned(),
                ]),
            )
            .expect("register the agent");
        }
        app.manage(Mutex::new(AppBackend::with_paths(
            Some(state_path.clone()),
            Some(vault),
            Some(docs),
        )));
        app.manage(CodeModeRuntime::from_persisted(
            Some(state_path),
            crate::paths::PersistedCodeModeState {
                code_projects: vec![crate::paths::PersistedCodeProject {
                    id: "sklep".to_owned(),
                    name: "Sklep".to_owned(),
                    root_path: repo.to_string_lossy().into_owned(),
                    added_at: "2026-12-24T00:00:00Z".to_owned(),
                }],
            },
        ));
        app.manage(acp);
        let handle = app.handle().clone();
        let started = host_chat_start(
            &handle,
            &json!({ "text": "DŁUGO żółw", "partner": "acp:pol", "project": "Sklep" }),
        )
        .expect("host_chat_start");
        let stage = Self {
            dir,
            handle,
            thread_id: started["thread"]["id"].as_str().unwrap().to_owned(),
            session_id: started["sessionId"].as_str().unwrap().to_owned(),
            _app: app,
        };
        wait_for("half an answer", || {
            let session = stage.acp().session_live_by_id(&stage.session_id)?;
            (session.messages.last()?.text == "Połowa").then_some(())
        });
        stage
    }

    fn acp(&self) -> tauri::State<'_, AcpAgentsRuntime> {
        self.handle.state::<AcpAgentsRuntime>()
    }

    fn rpc(&self, method: &str, params: Value) {
        dispatch_backend_json(&self.handle, method, params).expect(method);
    }

    fn open(&self, notebook: &str) {
        let path = self.dir.path().join(notebook);
        self.rpc("vault.open", json!({ "path": path.to_string_lossy() }));
    }

    fn tell_agent(&self, file: &str) {
        std::fs::write(self.dir.path().join(file), "").unwrap();
    }

    /// A message sent while the agent still answers: it waits for the end of the answer.
    fn queue(&self, message: &str) {
        self.acp()
            .session_send_with_mode(&self.session_id, message.to_owned(), "queue")
            .unwrap();
    }

    fn session_is_ready(&self) {
        wait_for("the turn's end", || {
            let session = self.acp().session_live_by_id(&self.session_id)?;
            (session.status == "ready").then_some(())
        });
    }

    /// Waits until the follower of the session has written these messages, and no other, into
    /// the thread.
    fn thread_becomes(&self, expected: &[&str]) {
        let mut seen = Vec::new();
        let end = Instant::now() + Duration::from_secs(10);
        while seen != expected && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
            seen = self.thread_texts();
        }
        assert_eq!(seen, expected);
    }

    fn thread_texts(&self) -> Vec<String> {
        load_saved_threads(&self.handle)
            .into_iter()
            .find(|t| t.id == self.thread_id)
            .map(|t| t.messages.into_iter().map(|m| m.text).collect())
            .unwrap_or_default()
    }
}

#[test]
fn a_stopped_answer_and_what_is_said_after_it_are_kept_in_the_thread() {
    let stage = HalfAnswerStage::new();
    stage.acp().session_cancel(&stage.session_id).unwrap();
    stage.thread_becomes(&["DŁUGO żółw", "Połowa"]);
    stage
        .acp()
        .session_send_with_mode(&stage.session_id, "Dalej — zażółć".to_owned(), "")
        .unwrap();
    stage.thread_becomes(&[
        "DŁUGO żółw",
        "Połowa",
        "Dalej — zażółć",
        "Odpowiedź: Dalej — zażółć",
    ]);
    let live = stage.acp().session_live_by_id(&stage.session_id).unwrap();
    assert!(
        live.messages
            .iter()
            .all(|m| m.status.as_deref() != Some("streaming")),
        "no answer is being written any more: {:?}",
        live.messages
    );
}

#[test]
fn an_answer_stopped_by_the_message_sent_at_once_is_kept_in_the_thread() {
    let stage = HalfAnswerStage::new();
    stage
        .acp()
        .session_send_with_mode(&stage.session_id, "Inaczej — gęślą".to_owned(), "steer")
        .unwrap();
    stage.thread_becomes(&[
        "DŁUGO żółw",
        "Połowa",
        "Inaczej — gęślą",
        "Odpowiedź: Inaczej — gęślą",
    ]);
}

#[test]
fn an_answer_stopped_together_with_its_agent_is_kept_with_the_message_waiting_for_its_end() {
    let stage = HalfAnswerStage::new();
    stage.queue("Czekam — jaźń");
    tauri::async_runtime::block_on(crate::acp_agents::acp_session_stop(
        stage.handle.clone(),
        stage.session_id.clone(),
    ))
    .unwrap();
    assert_eq!(
        stage.thread_texts(),
        ["DŁUGO żółw", "Połowa", "Czekam — jaźń"]
    );
}

#[test]
fn a_message_held_after_a_stop_is_kept_when_the_agent_gets_the_notes() {
    let stage = HalfAnswerStage::new();
    stage.queue("Czekam — jaźń");
    stage.acp().session_cancel(&stage.session_id).unwrap();
    let switched =
        acp_thread_set_notes_access_blocking(&stage.handle, &stage.thread_id, true).unwrap();
    assert!(switched.restarted, "the agent starts anew: {switched:?}");
    assert_eq!(
        stage.thread_texts(),
        ["DŁUGO żółw", "Połowa", "Czekam — jaźń"]
    );
}

#[test]
fn a_message_held_after_a_stop_is_kept_when_another_agent_takes_the_thread_over() {
    let stage = HalfAnswerStage::new();
    stage.queue("Czekam — jaźń");
    stage.acp().session_cancel(&stage.session_id).unwrap();
    let sent = acp_thread_send_blocking(
        &stage.handle,
        Some(&stage.thread_id),
        "Przejmij — gęślą",
        Some("Sklep"),
        Some("build"),
        None,
        Some("drugi"),
        None,
        None,
        None,
        None,
        None,
        Some(true),
        None,
        Vec::new(),
        None,
        false,
    )
    .unwrap();
    assert_eq!(sent.agent_id.as_deref(), Some("drugi"));
    stage.thread_becomes(&[
        "DŁUGO żółw",
        "Połowa",
        "Czekam — jaźń",
        "Przejmij — gęślą",
        "Odpowiedź: Przejmij — gęślą",
    ]);
}

#[test]
fn an_agent_gone_in_the_middle_leaves_its_words_the_waiting_message_and_the_reason() {
    let stage = HalfAnswerStage::new();
    stage.queue("Czekam — jaźń");
    stage.tell_agent("die");
    let texts = wait_for("the agent's end in the thread", || {
        let texts = stage.thread_texts();
        (texts.len() > 3).then_some(texts)
    });
    assert_eq!(texts[..3], ["DŁUGO żółw", "Połowa", "Czekam — jaźń"]);
    // (Other tests change the process's language: only the reason itself is the same in all.)
    assert!(
        texts[3].ends_with(": ACP agent closed its standard output"),
        "{texts:?}"
    );
    assert_eq!(texts.len(), 4, "{texts:?}");
}

#[test]
fn a_failed_answer_is_told_in_the_interface_language() {
    let _isolated = brulion_tr::isolate_thread();
    for (language, text) in [
        ("en", "AI provider error: brak sieci"),
        ("pl", "Błąd dostawcy AI: brak sieci"),
        ("de", "KI-Anbieterfehler: brak sieci"),
    ] {
        brulion_tr::set_translator(brulion_tr::catalog_translator(language));
        assert_eq!(failed_ai_reply_text("brak sieci"), text);
    }
}

#[test]
fn an_answer_cut_by_the_end_of_the_app_is_kept_with_the_message_waiting_for_its_end() {
    let stage = HalfAnswerStage::new();
    stage.queue("Czekam — jaźń");
    stage.handle.manage(RemoteTerminalRuntime::new());
    crate::cleanup_on_exit(&stage.handle);
    assert_eq!(
        stage.thread_texts(),
        ["DŁUGO żółw", "Połowa", "Czekam — jaźń"]
    );
}

/// The agent is gone while another notebook is open: the thread is told once its own is.
#[test]
fn what_waited_for_an_agent_that_ended_waits_for_its_notebook() {
    let stage = HalfAnswerStage::new();
    stage.queue("Czekam — jaźń");
    stage.open("inny");
    stage.tell_agent("die");
    wait_for("the session's end", || {
        stage
            .acp()
            .session_poll_by_id(&stage.session_id)
            .is_none()
            .then_some(())
    });
    assert!(load_saved_threads(&stage.handle).is_empty());
    stage.open("notatnik");
    stage.thread_becomes(&[
        "DŁUGO żółw",
        "Połowa",
        "Czekam — jaźń",
        "Błąd dostawcy AI: ACP agent closed its standard output",
    ]);
}

/// An agent that starts slowly and then asks for a sign-in: once the user has signed in, it is
/// written to again in the same thread.
#[test]
fn an_agent_that_wanted_a_sign_in_takes_the_next_message() {
    let stage = HalfAnswerStage::new();
    stage.tell_agent("signed-out");
    let started = host_chat_start(
        &stage.handle,
        &json!({ "text": "Dzień dobry", "partner": "acp:drugi", "project": "Sklep" }),
    )
    .expect("host_chat_start");
    let session_id = started["sessionId"].as_str().unwrap().to_owned();
    wait_for("the wish for a sign-in", || {
        let session = stage.acp().session_live_by_id(&session_id)?;
        (session.status == "error").then_some(())
    });
    std::fs::remove_file(stage.dir.path().join("signed-out")).unwrap();
    host_chat_send(
        &stage.handle,
        &json!({ "path": started["path"], "text": "Już — żółw" }),
    )
    .expect("the next message is taken");
    wait_for("its answer", || {
        let session = stage.acp().session_live_by_id(&session_id)?;
        (session.messages.last()?.text == "Odpowiedź: Już — żółw").then_some(())
    });
}

/// What waited behind the message that met the wish for a sign-in does not go by itself later.
#[test]
fn a_line_behind_a_wish_for_a_sign_in_is_held() {
    let stage = HalfAnswerStage::new();
    stage.tell_agent("signed-out");
    let started = host_chat_start(
        &stage.handle,
        &json!({ "text": "Pierwsza", "partner": "acp:drugi", "project": "Sklep" }),
    )
    .expect("host_chat_start");
    let session_id = started["sessionId"].as_str().unwrap().to_owned();
    stage
        .acp()
        .session_send_with_mode(&session_id, "Druga — żółw".to_owned(), "queue")
        .unwrap();
    wait_for("the wish for a sign-in", || {
        let session = stage.acp().session_live_by_id(&session_id)?;
        (session.status == "error").then_some(())
    });
    let poll = stage.acp().session_poll_by_id(&session_id).unwrap();
    assert_eq!(poll.queued_prompts, ["Druga — żółw"]);
    assert!(poll.queue_held);
}

#[test]
fn a_message_after_a_turn_that_failed_unseen_keeps_the_reason() {
    let stage = HalfAnswerStage::new();
    let path = saved_thread_path(&stage.thread_id);
    stage.open("inny");
    stage.tell_agent("fail");
    wait_for("the turn's end", || {
        let session = stage.acp().session_live_by_id(&stage.session_id)?;
        (session.status == "error").then_some(())
    });
    host_chat_send(&stage.handle, &json!({ "path": path, "text": "Dalej" })).unwrap();
    wait_for("its answer", || {
        let session = stage.acp().session_live_by_id(&stage.session_id)?;
        (session.messages.last()?.text == "Odpowiedź: Dalej").then_some(())
    });
    stage.open("notatnik");
    stage.thread_becomes(&[
        "DŁUGO żółw",
        "Połowa",
        "Błąd dostawcy AI: Limit",
        "Dalej",
        "Odpowiedź: Dalej",
    ]);
}

/// The turn failed unseen, and the next one wipes its reason in the session.
#[test]
fn a_line_let_go_from_another_notebook_keeps_the_reason_for_its_own() {
    let stage = HalfAnswerStage::new();
    stage.queue("Czekam — jaźń");
    stage.open("inny");
    stage.tell_agent("fail");
    wait_for("the turn's end", || {
        let session = stage.acp().session_live_by_id(&stage.session_id)?;
        (session.status == "error").then_some(())
    });
    assert!(resume_acp_queue(&stage.handle, &stage.session_id).unwrap());
    wait_for("the answer to what waited", || {
        let session = stage.acp().session_live_by_id(&stage.session_id)?;
        (session.messages.last()?.text == "Odpowiedź: Czekam — jaźń").then_some(())
    });
    stage.open("notatnik");
    stage.thread_becomes(&[
        "DŁUGO żółw",
        "Połowa",
        "Błąd dostawcy AI: Limit",
        "Czekam — jaźń",
        "Odpowiedź: Czekam — jaźń",
    ]);
}

/// What is written for a thread goes into its own notebook, and makes none anew.
#[test]
fn a_turn_is_recorded_in_the_notebook_of_its_thread_alone() {
    let stage = HalfAnswerStage::new();
    let vault = read_active_vault_path_from_backend(&stage.handle);
    let record = |thread_id: &str| {
        let params = json!({ "threadId": thread_id, "userMessage": "Zażółć" });
        record_turn_in(&stage.handle, vault.as_deref(), params)
    };
    assert!(matches!(record(&stage.thread_id), Recorded::Written(_)));
    assert!(matches!(record("usunięty"), Recorded::Gone));
    assert_eq!(load_saved_threads(&stage.handle).len(), 1);
    stage.open("inny");
    assert!(matches!(record(&stage.thread_id), Recorded::NotNow));
    assert!(load_saved_threads(&stage.handle).is_empty());
    stage.open("notatnik");
    stage.rpc("lock.configure", json!({ "newPassphrase": "4829" }));
    stage.rpc("lock.lock", json!({}));
    assert!(matches!(record(&stage.thread_id), Recorded::NotNow));
}

/// A turn failed: its session stays, with what waits for it, and is followed again.
#[test]
fn a_line_let_go_after_a_failed_turn_is_answered_in_its_thread() {
    let stage = HalfAnswerStage::new();
    stage.queue("Czekam — jaźń");
    stage.tell_agent("fail");
    let failed = "Błąd dostawcy AI: Limit";
    stage.thread_becomes(&["DŁUGO żółw", "Połowa", failed]);
    tauri::async_runtime::block_on(crate::acp_agents::acp_discover_agents(stage.handle.clone()))
        .unwrap();
    // (Its follower has let go of it by then.)
    std::thread::sleep(ACP_THREAD_MIRROR_POLL * 3);
    tauri::async_runtime::block_on(crate::acp_agents::acp_session_resume_queue(
        stage.handle.clone(),
        stage.session_id.clone(),
    ))
    .unwrap();
    stage.thread_becomes(&[
        "DŁUGO żółw",
        "Połowa",
        failed,
        "Czekam — jaźń",
        "Odpowiedź: Czekam — jaźń",
    ]);
}

#[test]
fn an_answer_ended_while_another_notebook_is_open_waits_for_its_own() {
    let stage = HalfAnswerStage::new();
    stage.open("inny");
    stage.tell_agent("end");
    stage.session_is_ready();
    // (The follower looks at the session several times meanwhile.)
    std::thread::sleep(ACP_THREAD_MIRROR_POLL * 3);
    assert!(
        load_saved_threads(&stage.handle).is_empty(),
        "nothing of the thread is written into the other notebook"
    );
    stage.open("notatnik");
    stage.thread_becomes(&["DŁUGO żółw", "Połowa i reszta."]);
}

#[test]
fn a_thread_of_another_notebook_does_not_take_over_the_session_of_the_same_project() {
    let stage = HalfAnswerStage::new();
    let session_for = |thread_id: &str| {
        resolve_live_acp_session_for_thread(
            &stage.handle,
            Some(thread_id),
            Some("Sklep"),
            Some("build"),
            Some("Pół"),
        )
    };
    assert_eq!(session_for("nowy-wątek"), None, "it is the first thread's");
    stage.open("inny");
    assert_eq!(session_for("nowy-wątek"), None, "it still is");
    stage.open("notatnik");
    assert_eq!(
        session_for(&stage.thread_id).map(|s| s.session_id),
        Some(stage.session_id.clone())
    );
}

#[test]
fn p3_fault3_acp_thread_send_during_busy_turn_joins_queue_instead_of_refusing() {
    let stage = HalfAnswerStage::new();
    stage.queue("Czekam — jaźń");
    let res = acp_thread_send_blocking(
        &stage.handle,
        Some(&stage.thread_id),
        "Trzecia — ąćęłńóśźż",
        Some("Sklep"),
        Some("build"),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        Some(true),
        None,
        Vec::new(),
        None,
        false,
    )
    .expect("default UI send during turn-end race must join the queue instead of refusing");
    assert!(res.routed);
    assert!(res.queued);
    assert_eq!(
        res.queued_prompts,
        vec!["Czekam — jaźń".to_owned(), "Trzecia — ąćęłńóśźż".to_owned()]
    );
    stage.tell_agent("end");
    stage.thread_becomes(&[
        "DŁUGO żółw",
        "Połowa i reszta.",
        "Czekam — jaźń",
        "Odpowiedź: Czekam — jaźń",
        "Trzecia — ąćęłńóśźż",
        "Odpowiedź: Trzecia — ąćęłńóśźż",
    ]);
}

#[test]
fn an_answer_ended_while_the_app_is_locked_waits_for_the_unlock() {
    let stage = HalfAnswerStage::new();
    stage.rpc("lock.configure", json!({ "newPassphrase": "4829" }));
    stage.rpc("lock.lock", json!({}));
    stage.tell_agent("end");
    stage.session_is_ready();
    std::thread::sleep(ACP_THREAD_MIRROR_POLL * 3);
    stage.rpc("lock.unlock", json!({ "passphrase": "4829" }));
    stage.thread_becomes(&["DŁUGO żółw", "Połowa i reszta."]);
}

fn reload_threads_from_disk(vault_dir: &Path, device_data: &Path) -> Vec<AgentThread> {
    let cfg = crate::backend::device_state_config_for_platform(
        brulion_app_shell::PlatformKind::Linux,
        &device_data.to_string_lossy(),
        None,
    );
    let mut fresh = AppBackend::with_shell_config(
        Arc::new(brulion_vault::StdFs::new()),
        Arc::new(crate::backend::SystemHostClock::new()),
        brulion_app_shell::ShellConfig {
            platform: brulion_app_shell::PlatformKind::Linux,
            language: brulion_app_shell::UiLanguage::Pl,
            vault_path: Some(vault_dir.to_string_lossy().into_owned()),
            device_state: cfg,
            ..brulion_app_shell::ShellConfig::default()
        },
        None,
    );
    let listed = fresh
        .dispatch("agents.list", json!({}))
        .expect("agents.list");
    serde_json::from_value::<AgentsListResult>(listed)
        .expect("parse agents.list")
        .threads
}

fn reload_threads_after_unlock(
    vault_dir: &Path,
    device_data: &Path,
    passphrase: &str,
) -> Vec<AgentThread> {
    let cfg = crate::backend::device_state_config_for_platform(
        brulion_app_shell::PlatformKind::Linux,
        &device_data.to_string_lossy(),
        None,
    );
    let mut fresh = AppBackend::with_shell_config(
        Arc::new(brulion_vault::StdFs::new()),
        Arc::new(crate::backend::SystemHostClock::new()),
        brulion_app_shell::ShellConfig {
            platform: brulion_app_shell::PlatformKind::Linux,
            language: brulion_app_shell::UiLanguage::Pl,
            vault_path: Some(vault_dir.to_string_lossy().into_owned()),
            device_state: cfg,
            ..brulion_app_shell::ShellConfig::default()
        },
        None,
    );
    assert!(fresh.is_locked(), "reloaded locked vault must start locked");
    fresh
        .dispatch("lock.unlock", json!({ "passphrase": passphrase }))
        .expect("unlock");
    let listed = fresh
        .dispatch("agents.list", json!({}))
        .expect("agents.list");
    serde_json::from_value::<AgentsListResult>(listed)
        .expect("parse agents.list")
        .threads
}

#[test]
fn quit_persists_waiting_partial_and_owed_turns_while_another_notebook_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let vault_a = dir.path().join("notatnik-a");
    let vault_b = dir.path().join("notatnik-b");
    let device_data = dir.path().join("device-data");
    std::fs::create_dir_all(&vault_a).unwrap();
    std::fs::create_dir_all(&vault_b).unwrap();
    std::fs::create_dir_all(&device_data).unwrap();

    let cfg = crate::backend::device_state_config_for_platform(
        brulion_app_shell::PlatformKind::Linux,
        &device_data.to_string_lossy(),
        None,
    );
    let backend = AppBackend::with_shell_config(
        Arc::new(brulion_vault::StdFs::new()),
        Arc::new(crate::backend::SystemHostClock::new()),
        brulion_app_shell::ShellConfig {
            platform: brulion_app_shell::PlatformKind::Linux,
            language: brulion_app_shell::UiLanguage::Pl,
            vault_path: Some(vault_a.to_string_lossy().into_owned()),
            device_state: cfg,
            ..brulion_app_shell::ShellConfig::default()
        },
        None,
    );
    let acp = AcpAgentsRuntime::with_paths(None, None, None);
    let app = tauri::test::mock_app();
    app.manage(Mutex::new(backend));
    app.manage(acp);
    let handle = app.handle().clone();

    // Create a thread in Notebook A with Polish UTF-8 text.
    let created = dispatch_backend_json(
        &handle,
        "agents.recordTurn",
        json!({
            "threadId": "wątek-żółwia",
            "title": "Wątek żółwia",
            "userMessage": "Pierwsze pytanie — zażółć gęślą jaźń",
            "assistantMessage": "Pierwsza odpowiedź",
        }),
    )
    .expect("record initial turn");
    let thread_id = created["thread"]["id"].as_str().unwrap().to_owned();

    // Leave a sync conflict copy beside the thread file; it must stay untouched.
    let chats_a = vault_a.join(".brulion/chats");
    let orig_file = std::fs::read_dir(&chats_a)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .find(|n| n.ends_with(".json"))
        .expect("thread file");
    let conflict_name = orig_file.replace(".json", ".conflict-phone-20261225.json");
    let conflict_bytes =
        b"{\"id\":\"conflict-copy-untouched\",\"marker\":\"\xc5\xbc\xc3\xb3\xc5\x82w\"}";
    std::fs::write(chats_a.join(&conflict_name), conflict_bytes).unwrap();

    // Also create a second thread that will be deleted while Notebook B is open.
    let deleted_res = dispatch_backend_json(
        &handle,
        "agents.recordTurn",
        json!({
            "threadId": "thread-do-usuniecia",
            "userMessage": "Do usunięcia",
        }),
    )
    .expect("record deletable thread");
    let deleted_id = deleted_res["thread"]["id"].as_str().unwrap().to_owned();

    // Link live sessions to Notebook A while Notebook A is open.
    let session_id = "acp_quit_other_vault";
    let deleted_sid = "acp_quit_deleted";
    register_acp_thread_link_with_notes(&handle, session_id, &thread_id, HashSet::new(), None);
    register_acp_thread_link_with_notes(&handle, deleted_sid, &deleted_id, HashSet::new(), None);

    handle.state::<AcpAgentsRuntime>().insert_test_session(
        session_id,
        "working",
        "acp_proto_żółć",
        vec![AcpMessageDto {
            id: "m_partial".to_owned(),
            role: "assistant".to_owned(),
            text: "Połowa odpowiedzi — ąćęłńóśźż…".to_owned(),
            thoughts: Some("Myślę o żółwiu".to_owned()),
            status: Some("streaming".to_owned()),
            turn_id: Some("t1".to_owned()),
            timestamp_ms: 1_700_000_001_000,
        }],
        vec!["Wiadomość w kolejce — źdźbło".to_owned()],
        None,
    );
    handle.state::<AcpAgentsRuntime>().insert_test_session(
        deleted_sid,
        "working",
        "",
        vec![],
        vec!["Nie wskrzeszaj usuniętego wątku".to_owned()],
        None,
    );

    // Queue an already-owed notification turn for Notebook A's thread.
    {
        let links = acp_thread_links(&handle);
        links.owed.lock().unwrap().push(OwedTurn {
            vault: Some(vault_a.to_string_lossy().into_owned()),
            thread_id: thread_id.clone(),
            session_id: session_id.to_owned(),
            message_id: None,
            params: json!({
                "threadId": thread_id,
                "assistantMessage": "Powiadomienie oczekujące — łódź",
            }),
        });
    }

    // Switch to Notebook B.
    dispatch_backend_json(
        &handle,
        "vault.open",
        json!({ "path": vault_b.to_string_lossy() }),
    )
    .expect("open notebook B");

    // While Notebook B is open, sync brings a newer edit to Notebook A's thread file
    // and deletes `thread-do-usuniecia.json`.
    {
        let mut synced: AgentThread =
            serde_json::from_slice(&std::fs::read(chats_a.join(&orig_file)).unwrap()).unwrap();
        synced.title = "Przemianowany przez sync — ęą".to_owned();
        synced.updated_at_ms += 10_000;
        synced.messages.push(brulion_app_shell::AgentMessage {
            id: "sync-msg-1".to_owned(),
            role: AgentMessageRole::Assistant,
            text: "Wiadomość z telefonu — zażółć".to_owned(),
            timestamp: "12:05".to_owned(),
            thinking: None,
            work_log: None,
            plan: None,
            approval: None,
            changed_files: None,
            proposed_changes: None,
            question: None,
            drawings: None,
            plugin_events: None,
        });
        std::fs::write(
            chats_a.join(&orig_file),
            serde_json::to_vec_pretty(&synced).unwrap(),
        )
        .unwrap();
        let _ = std::fs::remove_file(chats_a.join("thread-do-usuniecia.json"));
    }

    // Simulate app quit.
    handle
        .state::<AcpAgentsRuntime>()
        .keep_conversations_on_exit(&handle);

    // Notebook B must stay completely empty (no cross-vault leak).
    assert!(reload_threads_from_disk(&vault_b, &device_data).is_empty());

    // Restart & read Notebook A from disk.
    let reloaded_a = reload_threads_from_disk(&vault_a, &device_data);
    assert_eq!(
        reloaded_a.len(),
        1,
        "deleted thread must not be resurrected; found {reloaded_a:?}"
    );
    let t = &reloaded_a[0];
    assert_eq!(t.id, thread_id);
    assert_eq!(t.title, "Przemianowany przez sync — ęą");
    assert_eq!(t.acp_session_id.as_deref(), Some("acp_proto_żółć"));
    let texts: Vec<&str> = t.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "Pierwsze pytanie — zażółć gęślą jaźń",
            "Pierwsza odpowiedź",
            "Wiadomość z telefonu — zażółć",
            "Powiadomienie oczekujące — łódź",
            "Połowa odpowiedzi — ąćęłńóśźż…",
            "Wiadomość w kolejce — źdźbło",
        ]
    );
    // Conflict copy must be byte-for-byte untouched.
    assert_eq!(
        std::fs::read(chats_a.join(&conflict_name)).unwrap(),
        conflict_bytes
    );
}

#[test]
fn quit_persists_behind_app_lock_and_refuses_encrypted_thread_files() {
    let dir = tempfile::tempdir().unwrap();
    let vault_a = dir.path().join("notatnik-locked");
    let device_data = dir.path().join("device-data");
    std::fs::create_dir_all(&vault_a).unwrap();
    std::fs::create_dir_all(&device_data).unwrap();

    let cfg = crate::backend::device_state_config_for_platform(
        brulion_app_shell::PlatformKind::Linux,
        &device_data.to_string_lossy(),
        None,
    );
    let backend = AppBackend::with_shell_config(
        Arc::new(brulion_vault::StdFs::new()),
        Arc::new(crate::backend::SystemHostClock::new()),
        brulion_app_shell::ShellConfig {
            platform: brulion_app_shell::PlatformKind::Linux,
            language: brulion_app_shell::UiLanguage::Pl,
            vault_path: Some(vault_a.to_string_lossy().into_owned()),
            device_state: cfg,
            ..brulion_app_shell::ShellConfig::default()
        },
        None,
    );
    let acp = AcpAgentsRuntime::with_paths(None, None, None);
    let app = tauri::test::mock_app();
    app.manage(Mutex::new(backend));
    app.manage(acp);
    let handle = app.handle().clone();

    // Configure App Lock with Polish passphrase.
    dispatch_backend_json(
        &handle,
        "lock.configure",
        json!({ "newPassphrase": "źdźbło" }),
    )
    .expect("configure lock");

    // Thread 1: regular plain `.brulion/chats/*.json` thread.
    let t_plain = dispatch_backend_json(
        &handle,
        "agents.recordTurn",
        json!({
            "threadId": "thread-plain",
            "userMessage": "Start za blokadą",
        }),
    )
    .expect("create plain thread")["thread"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Thread 2: encrypted on disk (Meld Encrypt payload replacing `.json`).
    let t_enc = dispatch_backend_json(
        &handle,
        "agents.recordTurn",
        json!({
            "threadId": "thread-encrypted",
            "userMessage": "Tajny początek",
        }),
    )
    .expect("create enc thread")["thread"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let chats_dir = vault_a.join(".brulion/chats");
    let enc_path = chats_dir.join("thread-encrypted.json");
    let meld_ciphertext = "{\n  \"version\": \"3.0\",\n  \"hint\": \"hint\",\n  \"encodedData\": \"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\",\n  \"kdf\": {\n    \"name\": \"PBKDF2\",\n    \"hash\": \"SHA-512\",\n    \"iterations\": 1000,\n    \"salt\": \"AAAAAAAAAAAAAAAAAAAAAA==\"\n  },\n  \"cipher\": {\n    \"name\": \"AES-GCM\",\n    \"keyLength\": 256,\n    \"iv\": \"AAAAAAAAAAAAAAAA\"\n  }\n}";
    std::fs::write(&enc_path, meld_ciphertext.as_bytes()).unwrap();

    register_acp_thread_link_with_notes(&handle, "sid_plain", &t_plain, HashSet::new(), None);
    register_acp_thread_link_with_notes(&handle, "sid_enc", &t_enc, HashSet::new(), None);

    handle.state::<AcpAgentsRuntime>().insert_test_session(
        "sid_plain",
        "working",
        "",
        vec![AcpMessageDto {
            id: "m_lock_partial".to_owned(),
            role: "assistant".to_owned(),
            text: "Część odpowiedzi za blokadą — ąćęłńóśźż".to_owned(),
            thoughts: None,
            status: Some("streaming".to_owned()),
            turn_id: Some("t1".to_owned()),
            timestamp_ms: 1_700_000_002_000,
        }],
        vec!["W kolejce za blokadą — żółć".to_owned()],
        None,
    );
    handle.state::<AcpAgentsRuntime>().insert_test_session(
        "sid_enc",
        "working",
        "",
        vec![],
        vec!["SEKRET-NIE-ZAPISYWAC-JAWNIE-ąćęłńóśźż".to_owned()],
        None,
    );

    // Engage App Lock before quitting.
    dispatch_backend_json(&handle, "lock.lock", json!({})).expect("lock app");

    // Quit while locked.
    handle
        .state::<AcpAgentsRuntime>()
        .keep_conversations_on_exit(&handle);

    // Encrypted thread file must be byte-for-byte intact and no plaintext leak anywhere!
    assert_eq!(
        std::fs::read(&enc_path).unwrap(),
        meld_ciphertext.as_bytes()
    );
    for entry in std::fs::read_dir(&chats_dir).unwrap() {
        let entry = entry.unwrap();
        let raw = std::fs::read(entry.path()).unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(
            !text.contains("SEKRET-NIE-ZAPISYWAC-JAWNIE"),
            "plaintext leaked into {:?}: {text}",
            entry.path()
        );
    }

    // Restart fresh backend, unlock, and read the plain thread back.
    let reloaded = reload_threads_after_unlock(&vault_a, &device_data, "źdźbło");
    let plain = reloaded
        .iter()
        .find(|t| t.id == t_plain)
        .expect("plain thread present after unlock");
    let texts: Vec<&str> = plain.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "Start za blokadą",
            "Część odpowiedzi za blokadą — ąćęłńóśźż",
            "W kolejce za blokadą — żółć",
        ]
    );
}
