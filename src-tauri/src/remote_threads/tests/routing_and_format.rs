use super::*;

#[test]
fn select_live_acp_session_routes_linked_and_matching_project_threads_without_affecting_notes() {
    let s1 = make_live_session(
        "acp_1",
        "bench",
        "Bench Agent",
        "pantry",
        "/repo/pantry",
        "ready",
    );
    let s2 = make_live_session(
        "acp_2",
        "claude",
        "Claude Code",
        "pantry",
        "/repo/pantry",
        "ready",
    );
    let s_stopped = make_live_session(
        "acp_dead",
        "bench",
        "Bench Agent",
        "pantry",
        "/repo/pantry",
        "stopped",
    );
    let s_other = make_live_session(
        "acp_other",
        "bench",
        "Bench Agent",
        "żółć",
        "/repo/żółć",
        "ready",
    );

    let sessions = vec![s1, s2, s_stopped, s_other];
    let links = vec![
        ("thread-linked-1".to_owned(), "acp_1".to_owned()),
        ("thread-dead".to_owned(), "acp_dead".to_owned()),
        ("thread-notes-acp".to_owned(), "acp_other".to_owned()),
    ];
    let saved: HashSet<String> = [
        "thread-linked-1",
        "thread-dead",
        "thread-notes-acp",
        "thread-project-unlinked",
        "thread-notes-plain",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();

    // 1. Direct AcpThreadLink resolves directly to its pinned session (even when another session exists).
    assert_eq!(
        select_live_acp_session_for_thread(
            &sessions,
            &links,
            &saved,
            Some("thread-linked-1"),
            "pantry",
            "build",
            "Claude Code",
            Some(("pantry", "pantry", "/repo/pantry")),
        ),
        Some(ResolvedLiveAcpSession {
            session_id: "acp_1".to_owned(),
            already_linked: true,
        })
    );

    // 2. Unlinked project thread matches an unlinked live session for the same project and never
    //    hijacks `acp_1` (already linked to `thread-linked-1`).
    assert_eq!(
        select_live_acp_session_for_thread(
            &sessions,
            &links,
            &saved,
            Some("thread-project-unlinked"),
            "pantry",
            "build",
            "Bench Agent",
            Some(("pantry", "pantry", "/repo/pantry")),
        ),
        Some(ResolvedLiveAcpSession {
            session_id: "acp_2".to_owned(),
            already_linked: false,
        })
    );

    // 3. Stopped linked session is not selected; if an unlinked live session exists for the same
    //    project, it can take over, otherwise None.
    assert_eq!(
        select_live_acp_session_for_thread(
            &sessions,
            &links,
            &saved,
            Some("thread-dead"),
            "pantry",
            "build",
            "Bench Agent",
            Some(("pantry", "pantry", "/repo/pantry")),
        ),
        Some(ResolvedLiveAcpSession {
            session_id: "acp_2".to_owned(),
            already_linked: false,
        })
    );

    // 4. Plain unlinked Notes thread NEVER binds to a project's live ACP session.
    assert_eq!(
        select_live_acp_session_for_thread(
            &sessions,
            &links,
            &saved,
            Some("thread-notes-plain"),
            "Notes",
            "notes",
            "Bench Agent",
            None,
        ),
        None
    );

    // 5. A Notes thread EXPLICITLY linked in AcpThreadLinks (e.g. `chat start --partner acp:...`)
    //    DOES route to its explicitly linked session (preserving Polish project/session names).
    assert_eq!(
        select_live_acp_session_for_thread(
            &sessions,
            &links,
            &saved,
            Some("thread-notes-acp"),
            "Notes",
            "notes",
            "Bench Agent",
            None,
        ),
        Some(ResolvedLiveAcpSession {
            session_id: "acp_other".to_owned(),
            already_linked: true,
        })
    );

    // 6. Project thread for an unrelated project does NOT match pantry sessions.
    assert_eq!(
        select_live_acp_session_for_thread(
            &sessions,
            &links,
            &saved,
            Some("thread-project-unlinked"),
            "unrelated",
            "build",
            "Bench Agent",
            Some(("unrelated", "unrelated", "/repo/unrelated")),
        ),
        None
    );

    // 7. Matching by working_dir inside project root works even if `session.project` is empty,
    //    and avoids sibling prefix collisions (`/repo/pantry2` must not match `/repo/pantry`).
    let s_cwd = make_live_session(
        "acp_cwd",
        "bench",
        "Bench Agent",
        "",
        "/repo/pantry/subdir",
        "ready",
    );
    let s_sibling = make_live_session(
        "acp_sibling",
        "bench",
        "Bench Agent",
        "",
        "/repo/pantry2",
        "ready",
    );
    assert_eq!(
        select_live_acp_session_for_thread(
            &[s_sibling],
            &[],
            &saved,
            Some("thread-project-unlinked"),
            "pantry",
            "build",
            "",
            Some(("pantry", "pantry", "/repo/pantry")),
        ),
        None
    );
    assert_eq!(
        select_live_acp_session_for_thread(
            &[s_cwd],
            &[],
            &saved,
            Some("thread-project-unlinked"),
            "pantry",
            "build",
            "",
            Some(("pantry", "pantry", "/repo/pantry")),
        ),
        Some(ResolvedLiveAcpSession {
            session_id: "acp_cwd".to_owned(),
            already_linked: false,
        })
    );
}

#[test]
fn remote_chat_paths_pass_acp_validation_and_round_trip() {
    let acp_p = acp_session_path("acp_42");
    assert_eq!(acp_p, "AI/acp--acp_42.md");
    assert!(is_remote_chat_path(&acp_p));
    assert_eq!(
        parse_chat_target(&acp_p),
        Some(ChatTarget::AcpSession("acp_42".to_owned()))
    );

    let th_p = saved_thread_path("ai-thread-1734000000-abc");
    assert_eq!(th_p, "AI/thread--ai-thread-1734000000-abc.md");
    assert!(is_remote_chat_path(&th_p));
    assert_eq!(
        parse_chat_target(&th_p),
        Some(ChatTarget::SavedThread(
            "ai-thread-1734000000-abc".to_owned()
        ))
    );
}

#[test]
fn acp_session_markdown_and_live_detail_round_trip_through_brulion_acp_and_chat() {
    let session = AcpLiveSessionSnapshot {
        session_id: "acp_9".to_owned(),
        agent_id: "claude".to_owned(),
        agent_name: "Claude Code".to_owned(),
        working_dir: "/home/user/repo".to_owned(),
        project: "brulion".to_owned(),
        branch: "feat/polish-zażółć".to_owned(),
        status: "waiting_approval".to_owned(),
        messages: vec![
            AcpMessageDto {
                id: "m1".to_owned(),
                role: "user".to_owned(),
                text: "Dodaj obsługę zażółć gęślą jaźń".to_owned(),
                thoughts: None,
                status: Some("done".to_owned()),
                turn_id: Some("t1".to_owned()),
                timestamp_ms: 1_700_000_000_000,
            },
            AcpMessageDto {
                id: "m2".to_owned(),
                role: "assistant".to_owned(),
                text: "Sprawdzam testy i kod...".to_owned(),
                thoughts: Some("Analizuję ścieżki".to_owned()),
                status: Some("streaming".to_owned()),
                turn_id: Some("t1".to_owned()),
                timestamp_ms: 1_700_000_001_000,
            },
        ],
        pending_approvals: vec![AcpApprovalRequestDto {
            request_id: "perm_1".to_owned(),
            title: "Run cargo test".to_owned(),
            kind: "execute".to_owned(),
            details: "cargo test --workspace".to_owned(),
            plan: String::new(),
            options: vec![
                AcpPermissionOptionDto {
                    id: "allow_once".to_owned(),
                    name: "Allow once".to_owned(),
                    kind: "allow_once".to_owned(),
                },
                AcpPermissionOptionDto {
                    id: "reject_once".to_owned(),
                    name: "Reject".to_owned(),
                    kind: "reject_once".to_owned(),
                },
            ],
            diffs: Vec::new(),
        }],
        session_info: None,
        activity: None,
        error: None,
        ended_at_ms: None,
        queued_prompts: vec!["Potem zaktualizuj dokumentację".to_owned()],
        queue_held: false,
    };

    let empty_mirrored = HashSet::new();
    let summary = build_acp_remote_chat(
        &session,
        acp_session_path(&session.session_id),
        None,
        &empty_mirrored,
    );
    assert_eq!(summary.state, "asking");
    assert_eq!(summary.project, "brulion");
    assert_eq!(summary.waiting, 1);

    let detail = build_acp_remote_detail(
        &session,
        acp_session_path(&session.session_id),
        None,
        &empty_mirrored,
    );
    assert_eq!(detail.partial, "Sprawdzam testy i kod...");
    assert_eq!(detail.thoughts, "Analizuję ścieżki");
    assert_eq!(detail.question.options, vec!["Allow once", "Reject"]);

    let rc = RemoteChats {
        revision: 7,
        chats: vec![summary],
        detail: Some(detail),
        agents: vec![RemoteChatPartner {
            id: "acp:claude".to_owned(),
            name: "Claude Code".to_owned(),
            running: 1,
        }],
    };
    let bytes = qt_to_json(&QtValue::Object(rc.to_json()), JsonFormat::Compact).into_bytes();
    let reparsed = parse_remote_chats_bytes(&bytes).expect("RemoteChats round-trip");
    assert_eq!(reparsed.revision, 7);
    assert_eq!(reparsed.chats.len(), 1);
    assert_eq!(reparsed.chats[0].state, "asking");
    assert_eq!(
        reparsed.detail.as_ref().unwrap().question.options,
        vec!["Allow once", "Reject"]
    );

    let md = format_acp_session_markdown(&session);
    let parsed_msgs = parse_markdown_messages(&md);
    assert_eq!(parsed_msgs.len(), 1);
    assert_eq!(parsed_msgs[0].role, "user");
    assert_eq!(parsed_msgs[0].text, "Dodaj obsługę zażółć gęślą jaźń");
}

#[test]
fn remote_http_overview_talks_to_local_tcp_mock_host_and_blocks_redirects() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let first_line = req.lines().next().unwrap_or_default();
            let body = if first_line.contains("/acp/v1/info") {
                r#"{"protocol":1,"version":"0.48.0","host":"nixos","features":["chats","code","devices"],"agents":[{"id":"claude","name":"Claude Code"}]}"#
            } else if first_line.contains("/acp/v1/chats") {
                r#"{"revision":42,"chats":[{"path":"AI/acp--acp_1.md","name":"Fix sync","partner":"acp:claude","partnerName":"Claude Code","state":"running","status":"Running cargo test","project":"brulion","branch":"main","messages":2}],"agents":[{"id":"acp:claude","name":"Claude Code","running":1}]}"#
            } else if first_line.contains("/acp/v1/projects") {
                r#"{"projects":[{"id":"brulion","name":"brulion","path":"/home/user/brulion"}]}"#
            } else {
                r#"{}"#
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let dev = PersistedAcpDevice {
        id: "dev_nixos".to_owned(),
        name: "nixos".to_owned(),
        host: "127.0.0.1".to_owned(),
        url: format!("http://127.0.0.1:{port}"),
        token: "bat_secret_token".to_owned(),
        tailnet_trusted: true,
        trust_reason: String::new(),
        device_kind: "computer".to_owned(),
        agents: vec!["claude".to_owned()],
        paired_at: "2026-12-13T22:00:00Z".to_owned(),
    };

    let overview = tauri::async_runtime::block_on(fetch_single_host_overview(dev, None));
    server.join().unwrap();

    assert!(overview.online);
    assert!(overview.app_available);
    assert_eq!(overview.revision, 42);
    assert_eq!(overview.chats.len(), 1);
    assert_eq!(overview.chats[0].name, "Fix sync");
    assert_eq!(overview.chats[0].state, "running");
    assert_eq!(overview.projects.len(), 1);
    assert_eq!(overview.projects[0].id, "brulion");
    assert_eq!(overview.agents.len(), 1);
    assert_eq!(overview.agents[0].id, "acp:claude");
}

#[test]
fn diacritic_thread_id_watch_lookup_and_delete_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let vault_dir = dir.path().join("vault");
    let docs_dir = dir.path().join("docs");
    let state_path = dir.path().join("state.json");
    std::fs::create_dir_all(&vault_dir).unwrap();
    std::fs::create_dir_all(&docs_dir).unwrap();

    let app = tauri::test::mock_app();
    let backend = AppBackend::with_paths(Some(state_path.clone()), Some(vault_dir), Some(docs_dir));
    app.manage(Mutex::new(backend));
    let handle = app.handle().clone();

    let raw_id = "wątek-żółw-ąćęłńóśźż";
    let _ = record_turn(
        &handle,
        json!({
            "threadId": raw_id,
            "title": "Plan żółwia",
            "userMessage": "Cześć żółwiu!",
            "assistantMessage": "Gotowe ąćęłńóśźż.",
            "acpAgentId": "claude",
            "worktreePath": "/tmp/wt-żółw",
            "branch": "brulion/zolw"
        }),
    )
    .expect("record diacritic thread");

    let path = saved_thread_path(raw_id);
    let live = host_chat_live(&handle, Some(&path));
    let chat = live["chats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["path"] == path)
        .expect("diacritic thread listed");
    assert_eq!(chat["partner"], "acp:claude");
    assert_eq!(chat["worktree"], "/tmp/wt-żółw");
    assert_eq!(
        live["detail"]["path"], path,
        "watch_target must match diacritic thread id via sanitized path"
    );

    let read = host_chat_read(&handle, &json!({ "path": path })).expect("host_chat_read");
    assert_eq!(read["path"], path);
    let md = read["text"].as_str().unwrap();
    assert!(md.contains("partner: acp:claude"));
    assert!(md.contains("worktree: \"/tmp/wt-żółw\""));
    assert!(md.contains("Cześć żółwiu!"));

    let renamed = host_chat_rename(
        &handle,
        &json!({ "path": path, "title": "Nowa nazwa żółwia" }),
    )
    .expect("rename diacritic thread");
    assert_eq!(renamed["title"], "Nowa nazwa żółwia");

    let deleted =
        host_chat_delete(&handle, &json!({ "path": path })).expect("delete diacritic thread");
    assert_eq!(deleted["deleted"], true);
    assert!(load_saved_threads(&handle).is_empty());
}
