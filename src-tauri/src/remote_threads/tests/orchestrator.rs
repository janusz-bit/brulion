use super::*;

fn make_saved_thread_for_orchestrator(
    id: &str,
    title: &str,
    project: &str,
    mode: AgentMode,
    messages: Vec<brulion_app_shell::AgentMessage>,
) -> AgentThread {
    AgentThread {
        id: id.to_owned(),
        title: title.to_owned(),
        project: project.to_owned(),
        branch: None,
        model: "Claude Code".to_owned(),
        mode,
        state: AgentThreadState::Idle,
        updated_ago: "now".to_owned(),
        unread: Some(false),
        changed_files_count: 0,
        messages,
        parent_thread_id: None,
        fork_from_message_id: None,
        branch_label: None,
        updated_at_ms: 1_700_000_000_000,
        notes_access: None,
        acp_agent_id: None,
        acp_session_id: None,
        worktree_path: None,
        env_mode: None,
        target_device_id: None,
        preset_id: None,
        switched_tools: std::collections::BTreeMap::new(),
    }
}

fn make_agent_msg(id: &str, role: AgentMessageRole, text: &str) -> brulion_app_shell::AgentMessage {
    brulion_app_shell::AgentMessage {
        id: id.to_owned(),
        role,
        text: text.to_owned(),
        timestamp: "12:00".to_owned(),
        thinking: None,
        work_log: None,
        plan: None,
        approval: None,
        changed_files: None,
        proposed_changes: None,
        question: None,
        drawings: None,
        plugin_events: None,
    }
}

fn make_discovered_agent(id: &str, name: &str, installed: bool) -> AcpAgentInfoDto {
    AcpAgentInfoDto {
        id: id.to_owned(),
        name: name.to_owned(),
        command: id.to_owned(),
        args: Vec::new(),
        installed,
        resolved_path: installed.then(|| format!("/usr/bin/{id}")),
        protocol: "acp".to_owned(),
        note: None,
    }
}

#[test]
fn slugify_thread_title_folds_polish_diacritics_and_handles_empty() {
    assert_eq!(
        slugify_thread_title("Dodaj żółty moduł ąćęłńóśźż"),
        "dodaj-zolty-modul-acelnoszz"
    );
    assert_eq!(
        slugify_thread_title("  Zażółć gęślą jaźń!\nDruga linia ignorowana"),
        "zazolc-gesla-jazn"
    );
    assert_eq!(slugify_thread_title("!!!   ---"), "thread");
}

#[test]
fn handoff_and_delegation_context_preserve_polish_utf8_and_truncate_safely() {
    let mut thread = make_saved_thread_for_orchestrator(
        "th-1",
        "Refaktoryzacja żółwia ąćęłńóśźż",
        "sklep",
        AgentMode::Build,
        vec![
            make_agent_msg("m1", AgentMessageRole::User, "Pierwsze pytanie: zażółć"),
            make_agent_msg("m2", AgentMessageRole::Assistant, "Odpowiedź z gęślą jaźń"),
            make_agent_msg("m3", AgentMessageRole::User, "Kolejny krok po m2"),
        ],
    );

    let handoff = build_handoff_context(&thread).expect("handoff context");
    assert!(handoff.contains("Refaktoryzacja żółwia ąćęłńóśźż"));
    assert!(handoff.contains("USER: Pierwsze pytanie: zażółć"));
    assert!(handoff.contains("ASSISTANT: Odpowiedź z gęślą jaźń"));
    assert!(handoff.contains("USER: Kolejny krok po m2"));
    assert!(handoff.chars().count() <= MAX_HANDOFF_CONTEXT_CHARS + 1);

    // Delegation truncated at m2 must omit m3.
    let delegated = build_delegation_context(&thread, Some("m2")).expect("delegation context");
    assert!(delegated.contains("sklep"));
    assert!(delegated.contains("Odpowiedź z gęślą jaźń"));
    assert!(!delegated.contains("Kolejny krok po m2"));

    // Very long multi-byte Polish messages must truncate cleanly on UTF-8 char boundaries.
    let huge_polish = "żółć ".repeat(1500);
    thread.messages.push(make_agent_msg(
        "m4",
        AgentMessageRole::Assistant,
        &huge_polish,
    ));
    let capped = build_handoff_context(&thread).expect("capped handoff");
    assert!(capped.chars().count() <= MAX_HANDOFF_CONTEXT_CHARS + 1);
    assert!(capped.contains("żółć"));
}

#[test]
fn auto_worktree_base_branch_validation_and_scratch_dir_creation() {
    // Base branch validation rejects flag injection, NUL/control chars, and traversal.
    for bad in [
        "",
        "-evil",
        "--upload-pack=sh",
        "main\0evil",
        "main\nevil",
        "../etc",
        "main@{0}",
        "a b",
        "bad:ref",
    ] {
        assert!(
            validate_base_branch_ref(bad).is_err(),
            "expected base branch '{bad:?}' to be rejected"
        );
    }
    for good in ["main", "origin/main", "HEAD", "feat/zażółć"] {
        assert_eq!(validate_base_branch_ref(good).unwrap(), good);
    }

    // Real temporary git repo for worktree creation + deduplication + flag rejection.
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    let wt_root = tmp.path().join("worktrees");
    let scratch_root = tmp.path().join("scratch");
    std::fs::create_dir_all(&repo).unwrap();

    let run_git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&repo)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.email", "test@brulion.local"]);
    run_git(&["config", "user.name", "Test"]);
    std::fs::write(repo.join("README.md"), "# Test\n").unwrap();
    run_git(&["add", "README.md"]);
    run_git(&["commit", "-m", "init"]);

    // Reject flag injection before touching git.
    let err = create_auto_worktree_in_root(
        &repo,
        &wt_root,
        "Sklep Żółw",
        "Dodaj żółty moduł",
        Some("-evil"),
    )
    .unwrap_err();
    assert!(err.contains("Invalid base branch"), "{err}");

    // First auto-worktree folds Polish diacritics cleanly.
    let (wt1, br1) = create_auto_worktree_in_root(
        &repo,
        &wt_root,
        "Sklep Żółw",
        "Dodaj żółty moduł ąćęłńóśźż",
        Some("main"),
    )
    .expect("create first worktree");
    assert!(Path::new(&wt1).is_dir(), "worktree dir missing: {wt1}");
    assert!(
        wt1.ends_with("sklep-zolw/dodaj-zolty-modul-acelnoszz"),
        "{wt1}"
    );
    assert_eq!(br1, "brulion/dodaj-zolty-modul-acelnoszz");

    // Second worktree for the same prompt deduplicates to `-2`.
    let (wt2, br2) = create_auto_worktree_in_root(
        &repo,
        &wt_root,
        "Sklep Żółw",
        "Dodaj żółty moduł ąćęłńóśźż",
        None,
    )
    .expect("create deduplicated worktree");
    assert!(Path::new(&wt2).is_dir());
    assert!(
        wt2.ends_with("sklep-zolw/dodaj-zolty-modul-acelnoszz-2"),
        "{wt2}"
    );
    assert_eq!(br2, "brulion/dodaj-zolty-modul-acelnoszz-2");

    // Scratch directory auto-creation & deduplication.
    let s1 = create_scratch_dir_in_root(&scratch_root, "2026-12-19", "Notatka żółwia")
        .expect("scratch 1");
    let s2 = create_scratch_dir_in_root(&scratch_root, "2026-12-19", "Notatka żółwia")
        .expect("scratch 2");
    assert!(Path::new(&s1).is_dir());
    assert!(Path::new(&s2).is_dir());
    assert!(s1.ends_with("2026-12-19-notatka-zolwia"), "{s1}");
    assert!(s2.ends_with("2026-12-19-notatka-zolwia-2"), "{s2}");
}

#[test]
fn auto_start_routing_notes_isolation_agent_priority_and_workspace_resolution() {
    // 1. Notes mode defaults notes_access = true; T3Code build/plan defaults false;
    //    explicit notes_access = Some(true) on T3Code project enables BOTH code cwd + notes MCP.
    assert_eq!(
        resolve_effective_mode_and_notes_access(None, None, Some("Notes"), None),
        ("notes", true)
    );
    assert_eq!(
        resolve_effective_mode_and_notes_access(None, None, Some("brulion"), None),
        ("build", false)
    );
    assert_eq!(
        resolve_effective_mode_and_notes_access(Some("plan"), None, Some("brulion"), None),
        ("plan", false)
    );
    assert_eq!(
        resolve_effective_mode_and_notes_access(Some("build"), Some(true), Some("brulion"), None),
        ("build", true)
    );
    let mut saved_code_with_notes = make_saved_thread_for_orchestrator(
        "th-code",
        "Kod + Notatki",
        "brulion",
        AgentMode::Build,
        Vec::new(),
    );
    saved_code_with_notes.notes_access = Some(true);
    assert_eq!(
        resolve_effective_mode_and_notes_access(None, None, None, Some(&saved_code_with_notes)),
        ("build", true)
    );

    // 2. Agent selection priority: explicit -> model -> saved -> priority list -> custom -> NeedsSetup.
    let agents = vec![
        make_discovered_agent("gemini", "Gemini CLI", true),
        make_discovered_agent("codex", "Codex", true),
        make_discovered_agent("claude", "Claude Code", false),
        make_discovered_agent("my-custom", "My Custom ACP", true),
    ];
    // Priority picks codex over gemini/custom when claude is not installed.
    assert_eq!(
        resolve_target_acp_agent(&agents, None, None, None, None, true),
        AgentResolutionOutcome::Selected(ResolvedAgentChoice {
            agent_id: "codex".to_owned(),
            agent_name: "Codex".to_owned(),
            explicit: false,
        })
    );
    // Model hint with `acp:` prefix selects matching installed agent.
    assert_eq!(
        resolve_target_acp_agent(&agents, None, Some("acp:my-custom"), None, None, true),
        AgentResolutionOutcome::Selected(ResolvedAgentChoice {
            agent_id: "my-custom".to_owned(),
            agent_name: "My Custom ACP".to_owned(),
            explicit: true,
        })
    );
    // Uninstalled explicit agent returns NeedsSetup.
    assert!(matches!(
        resolve_target_acp_agent(&agents, Some("claude"), None, None, None, true),
        AgentResolutionOutcome::NeedsSetup(_)
    ));
    // Remote device allows starting even when nothing is installed locally.
    let none_installed = vec![make_discovered_agent("claude", "Claude Code", false)];
    assert!(matches!(
        resolve_target_acp_agent(&none_installed, None, None, None, None, true),
        AgentResolutionOutcome::NeedsSetup(_)
    ));
    assert!(matches!(
        resolve_target_acp_agent(&none_installed, Some("claude"), None, None, Some("dev-1"), true),
        AgentResolutionOutcome::Selected(ResolvedAgentChoice { ref agent_id, .. }) if agent_id == "claude"
    ));

    // 3. T3Code project with notes_access=true STILL resolves cwd to the project folder (not vault).
    let tmp = tempfile::tempdir().unwrap();
    let proj_dir = tmp.path().join("my-repo");
    let vault_dir = tmp.path().join("my-vault");
    std::fs::create_dir_all(&proj_dir).unwrap();
    std::fs::create_dir_all(&vault_dir).unwrap();
    let proj_str = proj_dir.to_string_lossy().into_owned();
    let vault_str = vault_dir.to_string_lossy().into_owned();

    let ws_code = resolve_thread_workspace_in_roots(
        None,
        "my-repo",
        Some(("my-repo", "My Repo", &proj_str)),
        Some("local"),
        None,
        "Sprawdź kod i notatki",
        None,
        "build",
        Some(&vault_str),
        &tmp.path().join("wt"),
        &tmp.path().join("scratch"),
        "2026-12-19",
    )
    .expect("code workspace");
    assert_eq!(ws_code.working_dir, proj_str);
    assert_eq!(ws_code.env_mode, "local");

    let ws_notes = resolve_thread_workspace_in_roots(
        None,
        "Notes",
        None,
        None,
        None,
        "Podsumuj notatki",
        None,
        "notes",
        Some(&vault_str),
        &tmp.path().join("wt"),
        &tmp.path().join("scratch"),
        "2026-12-19",
    )
    .expect("notes workspace");
    assert_eq!(ws_notes.working_dir, vault_str);
    assert_eq!(ws_notes.env_mode, "notes");

    // 4. Notes mismatch detection strictly enforces isolation.
    assert!(!session_notes_mismatch(false, Some(false), false));
    assert!(session_notes_mismatch(false, Some(false), true));
    assert!(session_notes_mismatch(true, Some(true), false));
    assert!(session_notes_mismatch(true, None, false));
    assert!(!session_notes_mismatch(false, Some(true), true));
    assert!(session_notes_mismatch(false, Some(true), false));
}

#[cfg(unix)]
#[test]
fn acp_thread_orchestrator_end_to_end_send_notes_toggle_handoff_and_delegate() {
    let dir = tempfile::tempdir().unwrap();
    let vault_dir = dir.path().join("vault");
    let docs_dir = dir.path().join("docs");
    let repo_dir = dir.path().join("repo");
    let state_path = dir.path().join("shell-state.json");
    std::fs::create_dir_all(&vault_dir).unwrap();
    std::fs::create_dir_all(&docs_dir).unwrap();
    std::fs::create_dir_all(&repo_dir).unwrap();

    // Initialize a real git repo for the registered Code project.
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
    std::fs::write(repo_dir.join("lib.rs"), "pub fn ok() {}\n").unwrap();
    for args in [vec!["add", "lib.rs"], vec!["commit", "-m", "init"]] {
        let out = std::process::Command::new("git")
            .args(&args)
            .current_dir(&repo_dir)
            .output()
            .expect("git commit");
        assert!(out.status.success());
    }

    // Write a tiny real mock ACP agent script supporting initialize, session/new, session/prompt.
    let log_a = dir.path().join("wire-a.jsonl");
    let log_b = dir.path().join("wire-b.jsonl");
    let script_path = dir.path().join("mock-acp-orch.py");
    let script = r#"import json, sys

log_path = sys.argv[1]
agent_label = sys.argv[2]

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
            "result": {"sessionId": f"acp_sess_{agent_label}"},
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
                    "content": {"type": "text", "text": f"[{agent_label}] OK: {text}"},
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
                id: "sklep".to_owned(),
                name: "Sklep".to_owned(),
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
        .expect("register custom mock-a");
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
        .expect("register custom mock-b");

    app.manage(Mutex::new(backend));
    app.manage(code_mode);
    app.manage(acp_rt);

    let handle = app.handle().clone();

    // 1. Auto-start a T3Code project thread with mock-a (notes_access defaults to false).
    let sent = tauri::async_runtime::block_on(acp_thread_send(
        handle.clone(),
        None,
        "Sprawdź kod żółwia".to_owned(),
        Some("sklep".to_owned()),
        Some("build".to_owned()),
        None,
        Some("mock-a".to_owned()),
        None,
        Some("local".to_owned()),
        None,
        None,
        None,
        Some(true),
        None,
    ))
    .expect("acp_thread_send auto-start");

    assert!(sent.routed);
    assert!(!sent.needs_acp_setup);
    let thread_id = sent.thread_id.clone().expect("thread_id");
    let first_session_id = sent.session_id.clone().expect("session_id");
    assert_eq!(sent.agent_id.as_deref(), Some("mock-a"));
    assert_eq!(sent.notes_access, Some(false));
    assert_eq!(
        sent.working_dir.as_deref(),
        Some(repo_dir.to_string_lossy().as_ref())
    );
    assert_eq!(sent.env_mode.as_deref(), Some("local"));

    // Wait until first turn finishes and mirrors into the saved thread.
    wait_for("first turn ready and mirrored", || {
        let acp = handle.state::<AcpAgentsRuntime>();
        let poll = acp.session_poll_by_id(&first_session_id)?;
        if poll.status != "ready" {
            return None;
        }
        let _ = mirror_acp_session(&handle, &first_session_id);
        let saved = load_saved_threads(&handle)
            .into_iter()
            .find(|t| t.id == thread_id)?;
        (saved.messages.len() >= 2 && saved.acp_session_id.as_deref() == Some("acp_sess_MockA"))
            .then_some(())
    });

    // 2. Verify acp_thread_session surfaces enriched metadata including acp_session_id & working_dir.
    let sess_dto = tauri::async_runtime::block_on(acp_thread_session(
        handle.clone(),
        thread_id.clone(),
        Some("sklep".to_owned()),
        Some("build".to_owned()),
        None,
        Some(true),
    ))
    .expect("acp_thread_session");
    assert!(sess_dto.linked);
    assert_eq!(sess_dto.acp_session_id.as_deref(), Some("acp_sess_MockA"));
    assert_eq!(
        sess_dto.working_dir.as_deref(),
        Some(repo_dir.to_string_lossy().as_ref())
    );

    // 3. Toggle notes_access mid-thread via acp_thread_set_notes_access -> restarts cleanly!
    let toggled = tauri::async_runtime::block_on(acp_thread_set_notes_access(
        handle.clone(),
        thread_id.clone(),
        true,
    ))
    .expect("acp_thread_set_notes_access");
    assert!(toggled.ok);
    assert!(toggled.notes_access);
    assert!(toggled.restarted);
    let restarted_sid = toggled.session_id.clone().expect("restarted session_id");
    assert_ne!(restarted_sid, first_session_id);

    let saved_after_toggle = load_saved_threads(&handle)
        .into_iter()
        .find(|t| t.id == thread_id)
        .expect("saved thread");
    assert_eq!(saved_after_toggle.notes_access, Some(true));

    // Wait until restarted session handshake completes (`ready`).
    wait_for("restarted session ready", || {
        let acp = handle.state::<AcpAgentsRuntime>();
        let poll = acp.session_poll_by_id(&restarted_sid)?;
        (poll.status == "ready").then_some(())
    });

    // 4. Delegate from parent thread to mock-b (inheriting workspace & notes_access=true).
    let delegated = tauri::async_runtime::block_on(acp_thread_delegate(
        handle.clone(),
        thread_id.clone(),
        None,
        "mock-b".to_owned(),
        "Napisz testy dla żółwia".to_owned(),
        None,
        Some("same".to_owned()),
        None,
        None,
    ))
    .expect("acp_thread_delegate");
    assert!(delegated.routed);
    let child_id = delegated.thread_id.clone().expect("child_id");
    let child_sid = delegated.session_id.clone().expect("child_sid");
    assert_ne!(child_id, thread_id);
    assert_eq!(delegated.agent_id.as_deref(), Some("mock-b"));
    assert_eq!(
        delegated.working_dir.as_deref(),
        Some(repo_dir.to_string_lossy().as_ref())
    );

    let child_thread = load_saved_threads(&handle)
        .into_iter()
        .find(|t| t.id == child_id)
        .expect("child thread persisted");
    assert_eq!(
        child_thread.parent_thread_id.as_deref(),
        Some(thread_id.as_str())
    );
    assert_eq!(child_thread.notes_access, Some(true));
    assert!(
        child_thread
            .branch_label
            .as_deref()
            .is_some_and(|l| l.starts_with("Delegated → ")),
        "{:?}",
        child_thread.branch_label
    );

    // Wait for delegated child prompt to arrive at mock-b with parent delegation context.
    wait_for("mock-b received delegation context", || {
        let raw = std::fs::read_to_string(&log_b).ok()?;
        (raw.contains("Delegated task from parent thread")
            && raw.contains("Sprawdź kod żółwia")
            && raw.contains("Napisz testy dla żółwia"))
        .then_some(())
    });

    // 5. Switch agent mid-thread on parent thread from mock-a to mock-b via acp_thread_send
    //    -> stops restarted mock-a session and starts mock-b with conversation handoff context.
    let switched = tauri::async_runtime::block_on(acp_thread_send(
        handle.clone(),
        Some(thread_id.clone()),
        "Przejmij wątek w mock-b".to_owned(),
        Some("sklep".to_owned()),
        Some("build".to_owned()),
        None,
        Some("mock-b".to_owned()),
        None,
        None,
        None,
        None,
        None,
        Some(true),
        None,
    ))
    .expect("mid-thread agent switch");
    assert!(switched.routed);
    let switched_sid = switched.session_id.clone().expect("switched_sid");
    assert_ne!(switched_sid, restarted_sid);
    assert_eq!(switched.agent_id.as_deref(), Some("mock-b"));

    wait_for("mock-b received conversation handoff context", || {
        let raw = std::fs::read_to_string(&log_b).ok()?;
        (raw.contains("Conversation handoff from previous session")
            && raw.contains("Przejmij wątek w mock-b"))
        .then_some(())
    });

    // Cleanly stop spawned test sessions.
    let acp = handle.state::<AcpAgentsRuntime>();
    let _ = acp.stop_session_sync(&switched_sid);
    let _ = acp.stop_session_sync(&child_sid);
}

#[test]
fn scratch_project_labels_en_pl_de_and_session_option_extraction() {
    for label in [
        "scratch",
        "Scratch",
        "No project",
        "No project (Scratch)",
        "  no project (scratch)  ",
        "Bez projektu",
        "Bez projektu (Scratch)",
        "Ohne Projekt",
        "Ohne Projekt (Scratch)",
        "OHNE PROJEKT",
    ] {
        assert!(
            is_scratch_project_label(label),
            "expected scratch label: {label:?}"
        );
    }
    for non_scratch in ["", "brulion", "Notes", "Notatki", "Notizen", "Projekt Żółć"] {
        assert!(
            !is_scratch_project_label(non_scratch),
            "unexpected scratch match: {non_scratch:?}"
        );
    }

    // Empty / None session info yields empty maps.
    assert_eq!(
        extract_initial_config_from_session_info(None),
        (BTreeMap::new(), BTreeMap::new())
    );

    let info = AcpSessionInfoDto {
        title: "Sesja żółć".to_owned(),
        options: vec![
            AcpConfigOptionDto {
                id: "model".to_owned(),
                name: "Model".to_owned(),
                description: String::new(),
                category: "model".to_owned(),
                boolean: false,
                current_value: json!("beta"),
                choices: vec![AcpConfigChoiceDto {
                    value: "beta".to_owned(),
                    name: "Beta".to_owned(),
                    description: String::new(),
                    group: String::new(),
                }],
                via: "config".to_owned(),
            },
            AcpConfigOptionDto {
                id: "mode".to_owned(),
                name: "Mode".to_owned(),
                description: String::new(),
                category: "mode".to_owned(),
                boolean: false,
                current_value: json!("tryb-żółć"),
                choices: Vec::new(),
                via: "mode".to_owned(),
            },
            AcpConfigOptionDto {
                id: "thinking".to_owned(),
                name: "Thinking".to_owned(),
                description: String::new(),
                category: String::new(),
                boolean: true,
                current_value: json!(true),
                choices: Vec::new(),
                via: "config".to_owned(),
            },
            AcpConfigOptionDto {
                id: "verbose".to_owned(),
                name: "Verbose".to_owned(),
                description: String::new(),
                category: String::new(),
                boolean: true,
                current_value: json!(false),
                choices: Vec::new(),
                via: "config".to_owned(),
            },
            AcpConfigOptionDto {
                id: "   ".to_owned(),
                name: "Blank".to_owned(),
                description: String::new(),
                category: String::new(),
                boolean: false,
                current_value: json!("ignored"),
                choices: Vec::new(),
                via: "config".to_owned(),
            },
        ],
        commands: Vec::new(),
        usage: None,
    };
    let (str_cfg, bool_cfg) = extract_initial_config_from_session_info(Some(&info));
    assert_eq!(str_cfg.get("model").map(String::as_str), Some("beta"));
    assert_eq!(str_cfg.get("mode").map(String::as_str), Some("tryb-żółć"));
    assert_eq!(str_cfg.len(), 2);
    assert_eq!(bool_cfg.get("thinking"), Some(&true));
    assert_eq!(bool_cfg.get("verbose"), Some(&false));
    assert_eq!(bool_cfg.len(), 2);
}

#[test]
fn cleanup_created_workspace_removes_new_worktree_and_scratch_but_preserves_reused() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    let wt_root = tmp.path().join("worktrees");
    let scratch_root = tmp.path().join("scratch");
    std::fs::create_dir_all(&repo).unwrap();

    let run_git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&repo)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.email", "test@brulion.local"]);
    run_git(&["config", "user.name", "Test"]);
    std::fs::write(repo.join("README.md"), "# Test\n").unwrap();
    run_git(&["add", "README.md"]);
    run_git(&["commit", "-m", "init"]);

    let repo_str = repo.to_string_lossy().into_owned();

    // 1. Newly created git worktree + branch are both removed by cleanup_created_workspace.
    let fresh_wt = resolve_thread_workspace_in_roots(
        None,
        "sklep",
        Some(("sklep", "Sklep", &repo_str)),
        Some("worktree"),
        Some("main"),
        "Wyciek worktree żółć",
        None,
        "build",
        None,
        &wt_root,
        &scratch_root,
        "2026-12-19",
    )
    .expect("fresh worktree");
    let wt_path = fresh_wt.worktree_path.clone().expect("wt_path");
    let wt_branch = fresh_wt.branch.clone().expect("wt_branch");
    assert!(fresh_wt.created_worktree.is_some());
    assert!(Path::new(&wt_path).is_dir());
    assert!(list_local_git_branches(&repo).contains(&wt_branch));

    cleanup_created_workspace(&fresh_wt);
    assert!(
        !Path::new(&wt_path).exists(),
        "fresh worktree dir leaked: {wt_path}"
    );
    assert!(
        !list_local_git_branches(&repo).contains(&wt_branch),
        "fresh worktree branch leaked: {wt_branch}"
    );

    // 2. Reused existing saved worktree is NEVER deleted on cleanup.
    let keep_wt = resolve_thread_workspace_in_roots(
        None,
        "sklep",
        Some(("sklep", "Sklep", &repo_str)),
        Some("worktree"),
        Some("main"),
        "Istniejący worktree",
        None,
        "build",
        None,
        &wt_root,
        &scratch_root,
        "2026-12-19",
    )
    .expect("keep worktree");
    let mut saved = make_saved_thread_for_orchestrator(
        "th-existing-wt",
        "Existing",
        "sklep",
        AgentMode::Build,
        Vec::new(),
    );
    saved.worktree_path = keep_wt.worktree_path.clone();
    saved.branch = keep_wt.branch.clone();
    saved.env_mode = Some("worktree".to_owned());

    let reused = resolve_thread_workspace_in_roots(
        Some(&saved),
        "sklep",
        Some(("sklep", "Sklep", &repo_str)),
        Some("worktree"),
        None,
        "Kolejny prompt",
        None,
        "build",
        None,
        &wt_root,
        &scratch_root,
        "2026-12-19",
    )
    .expect("reused worktree");
    assert!(reused.created_worktree.is_none());
    cleanup_created_workspace(&reused);
    assert!(
        Path::new(keep_wt.worktree_path.as_deref().unwrap()).is_dir(),
        "reused worktree must be preserved"
    );

    // 3. German scratch label creates a scratch dir that cleanup_created_workspace removes.
    let scratch_ws = resolve_thread_workspace_in_roots(
        None,
        "Ohne Projekt (Scratch)",
        None,
        None,
        None,
        "Szybki szkic żółć",
        None,
        "build",
        None,
        &wt_root,
        &scratch_root,
        "2026-12-19",
    )
    .expect("german scratch workspace");
    assert_eq!(scratch_ws.env_mode, "scratch");
    assert!(scratch_ws.created_scratch_dir.is_some());
    let scratch_path = scratch_ws.working_dir.clone();
    assert!(Path::new(&scratch_path).is_dir());
    cleanup_created_workspace(&scratch_ws);
    assert!(
        !Path::new(&scratch_path).exists(),
        "fresh scratch dir leaked: {scratch_path}"
    );
}

#[cfg(unix)]
#[test]
fn acp_notes_toggle_preserves_options_error_rollback_stops_sessions_and_remote_notes_access() {
    let dir = tempfile::tempdir().unwrap();
    let vault_dir = dir.path().join("vault");
    let docs_dir = dir.path().join("docs");
    let repo_dir = dir.path().join("repo");
    let state_path = dir.path().join("shell-state.json");
    std::fs::create_dir_all(&vault_dir).unwrap();
    std::fs::create_dir_all(&docs_dir).unwrap();
    std::fs::create_dir_all(&repo_dir).unwrap();

    let log_path = dir.path().join("wire-opts.jsonl");
    let script_path = dir.path().join("mock-acp-opts.py");
    let script = r#"import json, sys

log_path = sys.argv[1]
state = {"model": "alpha", "effort": "low", "thinking": False}

def log(obj):
    with open(log_path, "a", encoding="utf-8") as f:
        f.write(json.dumps(obj, ensure_ascii=False) + "\n")

def send(obj):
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
        {
            "id": "thinking",
            "name": "Thinking",
            "type": "boolean",
            "currentValue": state["thinking"],
        },
    ]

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
                "agentInfo": {"name": "MockOpts", "version": "1.0.0"},
                "agentCapabilities": {"loadSession": True},
            },
        })
    elif method == "session/new":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"sessionId": "acp_opts_sess", "configOptions": config_options()},
        })
    elif method == "session/set_config_option":
        cid = params.get("configId")
        val = params.get("value")
        if cid in state:
            state[cid] = val
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"configOptions": config_options()},
        })
    elif method == "session/prompt":
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": params.get("sessionId", "s1"),
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "OK żółć"},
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
                id: "sklep".to_owned(),
                name: "Sklep".to_owned(),
                root_path: repo_dir.to_string_lossy().into_owned(),
                added_at: "2026-12-19T00:00:00Z".to_owned(),
            }],
        },
    );
    let acp_rt = AcpAgentsRuntime::with_paths(Some(state_path.clone()), None, None);
    acp_rt
        .manage_custom_agents(
            "add",
            Some("mock-opts".to_owned()),
            Some("Mock Opts".to_owned()),
            Some("python3".to_owned()),
            Some(vec![
                script_path.to_string_lossy().into_owned(),
                log_path.to_string_lossy().into_owned(),
            ]),
        )
        .expect("register mock-opts");

    app.manage(Mutex::new(backend));
    app.manage(code_mode);
    app.manage(acp_rt);
    let handle = app.handle().clone();

    // 1. Start a thread, change model=beta, effort=high, thinking=true, then toggle notes_access.
    let sent = tauri::async_runtime::block_on(acp_thread_send(
        handle.clone(),
        None,
        "Test zachowania opcji żółć".to_owned(),
        Some("sklep".to_owned()),
        Some("build".to_owned()),
        None,
        Some("mock-opts".to_owned()),
        None,
        Some("local".to_owned()),
        None,
        None,
        None,
        Some(true),
        None,
    ))
    .expect("start thread");
    let thread_id = sent.thread_id.expect("thread_id");
    let sid1 = sent.session_id.expect("session_id");

    wait_for("first session ready with configOptions", || {
        let acp = handle.state::<AcpAgentsRuntime>();
        let poll = acp.session_poll_by_id(&sid1)?;
        (poll.status == "ready" && poll.session_info.is_some()).then_some(())
    });

    let acp = handle.state::<AcpAgentsRuntime>();
    acp.session_set_option_sync(&sid1, "model".to_owned(), "beta".to_owned())
        .expect("set model");
    acp.session_set_option_sync(&sid1, "effort".to_owned(), "high".to_owned())
        .expect("set effort");
    acp.session_set_option_sync(&sid1, "thinking".to_owned(), "true".to_owned())
        .expect("set thinking");

    wait_for("options updated on live session", || {
        let poll = acp.session_poll_by_id(&sid1)?;
        let opts = &poll.session_info.as_ref()?.options;
        let model_ok = opts
            .iter()
            .any(|o| o.id == "model" && o.current_value == json!("beta"));
        let effort_ok = opts
            .iter()
            .any(|o| o.id == "effort" && o.current_value == json!("high"));
        let thinking_ok = opts
            .iter()
            .any(|o| o.id == "thinking" && o.current_value == json!(true));
        (model_ok && effort_ok && thinking_ok).then_some(())
    });

    // Toggle notes_access -> restarts session and MUST preserve model=beta, effort=high, thinking=true.
    let toggled = tauri::async_runtime::block_on(acp_thread_set_notes_access(
        handle.clone(),
        thread_id,
        true,
    ))
    .expect("toggle notes access");
    assert!(toggled.restarted);
    let sid2 = toggled.session_id.expect("restarted sid");
    assert_ne!(sid2, sid1);

    wait_for("restarted session preserves all options", || {
        let poll = acp.session_poll_by_id(&sid2)?;
        if poll.status != "ready" {
            return None;
        }
        let opts = &poll.session_info.as_ref()?.options;
        let model_ok = opts
            .iter()
            .any(|o| o.id == "model" && o.current_value == json!("beta"));
        let effort_ok = opts
            .iter()
            .any(|o| o.id == "effort" && o.current_value == json!("high"));
        let thinking_ok = opts
            .iter()
            .any(|o| o.id == "thinking" && o.current_value == json!(true));
        (model_ok && effort_ok && thinking_ok).then_some(())
    });
    let _ = acp.stop_session_sync(&sid2);

    // 2. host_chat_start wires notes_access=true for Notes threads and false by default for Code projects.
    let notes_res = host_chat_start(
        &handle,
        &json!({
            "partner": "acp:mock-opts",
            "project": "Notatki",
            "text": "Sprawdź notatkę żółć",
        }),
    )
    .expect("host_chat_start notes");
    assert_eq!(notes_res["thread"]["notesAccess"], json!(true));
    if let Some(sid) = notes_res["sessionId"].as_str() {
        let _ = acp.stop_session_sync(sid);
    }

    let code_res = host_chat_start(
        &handle,
        &json!({
            "partner": "acp:mock-opts",
            "project": "sklep",
            "text": "Sprawdź kod",
        }),
    )
    .expect("host_chat_start code");
    assert_eq!(code_res["thread"]["notesAccess"], json!(false));
    if let Some(sid) = code_res["sessionId"].as_str() {
        let _ = acp.stop_session_sync(sid);
    }

    // 3. Error rollback in acp_thread_send: when record_turn fails (no AppBackend managed),
    //    the newly spawned ACP session MUST be stopped so zero processes leak.
    let state_path2 = dir.path().join("shell-state-2.json");
    let no_backend_app = tauri::test::mock_app();
    let code_mode2 = CodeModeRuntime::from_persisted(
        Some(state_path2.clone()),
        crate::paths::PersistedCodeModeState {
            code_projects: vec![crate::paths::PersistedCodeProject {
                id: "sklep".to_owned(),
                name: "Sklep".to_owned(),
                root_path: repo_dir.to_string_lossy().into_owned(),
                added_at: "2026-12-19T00:00:00Z".to_owned(),
            }],
        },
    );
    let acp_rt2 = AcpAgentsRuntime::with_paths(Some(state_path2), None, None);
    acp_rt2
        .manage_custom_agents(
            "add",
            Some("mock-opts-rollback".to_owned()),
            Some("Mock Opts Rollback".to_owned()),
            Some("python3".to_owned()),
            Some(vec![
                script_path.to_string_lossy().into_owned(),
                log_path.to_string_lossy().into_owned(),
            ]),
        )
        .expect("register mock-opts-rollback on app2");
    no_backend_app.manage(code_mode2);
    no_backend_app.manage(acp_rt2);

    let err = tauri::async_runtime::block_on(acp_thread_send(
        no_backend_app.handle().clone(),
        None,
        "Prompt wywołujący błąd record_turn".to_owned(),
        Some("sklep".to_owned()),
        Some("build".to_owned()),
        None,
        Some("mock-opts-rollback".to_owned()),
        None,
        Some("local".to_owned()),
        None,
        None,
        None,
        Some(true),
        None,
    ))
    .expect_err("must fail when AppBackend is missing");
    assert!(!err.is_empty());

    let acp2 = no_backend_app.handle().state::<AcpAgentsRuntime>();
    let leaked: Vec<_> = acp2
        .all_sessions_live()
        .into_iter()
        .filter(|s| s.status != "stopped")
        .collect();
    assert!(
        leaked.is_empty(),
        "spawned ACP session leaked after record_turn failure: {leaked:?}"
    );
}

#[test]
fn remote_workspace_resolution_sets_code_project_slug_scratch_notes_and_worktree() {
    let tmp = tempfile::tempdir().unwrap();
    let saved = AgentThread {
        id: "t-remote".to_owned(),
        title: "Remote work".to_owned(),
        project: "Żółty Sklep".to_owned(),
        mode: AgentMode::Build,
        model: "Claude Code".to_owned(),
        state: AgentThreadState::Idle,
        updated_ago: String::new(),
        updated_at_ms: 0,
        unread: Some(false),
        changed_files_count: 0,
        messages: Vec::new(),
        parent_thread_id: None,
        fork_from_message_id: None,
        branch_label: None,
        acp_agent_id: Some("claude".to_owned()),
        notes_access: Some(false),
        env_mode: Some("worktree".to_owned()),
        worktree_path: Some("/srv/worktrees/zolty-sklep/feat-1".to_owned()),
        branch: Some("brulion/feat-1".to_owned()),
        acp_session_id: None,
        target_device_id: Some("dev_desktop".to_owned()),
        preset_id: None,
        switched_tools: std::collections::BTreeMap::new(),
    };

    let code_ws = resolve_thread_workspace_in_roots(
        Some(&saved),
        "Żółty Sklep",
        None,
        None,
        None,
        "Fix bug",
        Some("dev_desktop"),
        "build",
        None,
        tmp.path(),
        tmp.path(),
        "2026-12-20",
    )
    .unwrap();
    assert_eq!(code_ws.project_slug, "zolty-sklep");
    assert_eq!(code_ws.working_dir, "/srv/worktrees/zolty-sklep/feat-1");
    assert_eq!(code_ws.branch.as_deref(), Some("brulion/feat-1"));

    let notes_ws = resolve_thread_workspace_in_roots(
        None,
        "Notatki",
        None,
        None,
        None,
        "Podsumuj",
        Some("dev_desktop"),
        "notes",
        None,
        tmp.path(),
        tmp.path(),
        "2026-12-20",
    )
    .unwrap();
    assert_eq!(notes_ws.project_slug, "");
    assert_eq!(notes_ws.env_mode, "notes");

    let scratch_ws = resolve_thread_workspace_in_roots(
        None,
        "Bez projektu (scratch)",
        None,
        Some("scratch"),
        None,
        "Eksperyment",
        Some("dev_desktop"),
        "build",
        None,
        tmp.path(),
        tmp.path(),
        "2026-12-20",
    )
    .unwrap();
    assert_eq!(scratch_ws.project_slug, SCRATCH_PROJECT);
    assert_eq!(scratch_ws.env_mode, "scratch");
}
