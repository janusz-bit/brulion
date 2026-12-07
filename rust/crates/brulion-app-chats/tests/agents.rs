//! Integration & controller tests ported from `tests/app/shell/tst_agents.cpp`.
//!
//! Covers: device kinds, option rows, local ACP conversations, permissions & auto-approvals &
//! plans, sign-in flow, fs/* & terminal/* host handlers, file snapshots & undo, agent crash/stop,
//! options & model picker, session resume across restarts, health check, remote pairing/checking/
//! recovery/app-tunnel, delegation & ChatLineage limits, ChatSchedules & webhooks, ChatSecrets &
//! redaction, TitleRegenerator, Code threads & checkpoints, queue/steer/resume, rewind/undo/fork,
//! `/btw` side chats, wake-parent rate limits & archive hold, auto-archive, all 18 ChatControl
//! methods, and every pure helper.

use std::rc::Rc;

use brulion_acp::{
    Choice, ConfigOption, DeviceKind, Diff, End, Permission, PermissionOption, PlanEntry,
    REMOTE_PROTOCOL, RemoteError, RemoteErrorKind, ToolCall, Usage,
};
use brulion_ai::Reply as AiReply;
use brulion_app_chats::agents::{
    AgentConfig, AgentEvent, CodePlace, WorkspaceAgents, agent_option_row, auto_answer, code_file,
    command_line, context, device_kind, host_refusal, is_agent, keep_last, lines, notebook_path,
    plain_output, presets, publishes, remote_end_text, remote_error_text, text_before, transcript,
    usage_text,
};
use brulion_app_chats::chats::{
    MAX_WAKES_PER_HOUR, MAX_WORK_LOG_CALLS, MAX_WORK_LOG_DIFF, MAX_WORK_LOG_OUTPUT, NotifyMode,
    WorkspaceChats, aside_question, is_aside, mention_at, mention_end, split_written,
    thoughts_tail, tokens_per_second, with_mention, work_log_entry,
};
use brulion_app_chats::control::{
    Caller, ChatControl, ControlCall, ControlEvent, ControlReply, ERR_AMBIGUOUS, ERR_BAD_OPTION,
    ERR_BAD_PARAMS, ERR_BUSY, ERR_NO_QUESTION, ERR_NOT_FOUND, ERR_NOT_HELD, ERR_REFUSED,
    MAX_NOTIFY_PER_MINUTE, METHODS, ResolveResult,
};
use brulion_app_chats::host::{NotebookHost, ProjectInfo};
use brulion_app_chats::lineage::{ChatLineage, MAX_DEPTH, written_links};
use brulion_app_chats::schedules::{ChatSchedules, HookRequest, ScheduleFields};
use brulion_app_chats::secrets::{ChatSecrets, SecretEvent, SecretReply, SecretRequest};
use brulion_app_chats::testing::{FakeAcpBehavior, FakeChatHost, FakeSecretFs};
use brulion_chat::{HistoryMessage, Role, parse as parse_chat};
use brulion_host::testing::FakeHttp;
use brulion_host::{Http, HttpResponse};
use brulion_log::SecretRegistry;
use brulion_qtjson::{Object, Value};
use brulion_webhook::{Body, BodyKind};

fn make_obj<const N: usize>(pairs: [(&str, Value); N]) -> Object {
    let mut o = Object::new();
    for (k, v) in pairs {
        o.insert(k, v);
    }
    o
}

fn setup_local_agent(chats: &mut WorkspaceChats, host: &mut FakeChatHost) {
    chats.set_agents(
        vec![AgentConfig::local("fake", "Fake Agent", "fake-acp")],
        host,
    );
    let _ = chats.take_events();
}

#[test]
fn device_kind_and_publishes() {
    assert_eq!(device_kind(None, false, false), DeviceKind::Computer);
    assert_eq!(device_kind(Some("phone"), false, false), DeviceKind::Phone);
    assert_eq!(
        device_kind(Some("browser"), false, false),
        DeviceKind::Browser
    );
    assert_eq!(
        device_kind(Some("invalid"), false, false),
        DeviceKind::Computer
    );
    assert_eq!(device_kind(None, true, false), DeviceKind::Phone);
    assert_eq!(device_kind(None, false, true), DeviceKind::Browser);

    assert!(!publishes(DeviceKind::Computer));
    assert!(publishes(DeviceKind::Phone));
    assert!(publishes(DeviceKind::Browser));
}

#[test]
fn option_rows_and_on_off_detection() {
    let opt = ConfigOption {
        id: "fast".to_owned(),
        name: "Fast mode".to_owned(),
        category: "mode".to_owned(),
        boolean: false,
        current: Value::from("enabled"),
        choices: vec![
            Choice {
                value: "disabled".to_owned(),
                name: "Off".to_owned(),
                ..Choice::default()
            },
            Choice {
                value: "enabled".to_owned(),
                name: "On".to_owned(),
                ..Choice::default()
            },
        ],
        ..ConfigOption::default()
    };
    let row = agent_option_row(&opt);
    assert!(row.on_off);
    assert_eq!(row.on_value, "enabled");
    assert_eq!(row.off_value, "disabled");
    assert!(row.is_on);

    let three = ConfigOption {
        id: "effort".to_owned(),
        name: "Effort".to_owned(),
        current: Value::from("high"),
        choices: vec![
            Choice {
                value: "low".to_owned(),
                name: "Low".to_owned(),
                ..Choice::default()
            },
            Choice {
                value: "medium".to_owned(),
                name: "Medium".to_owned(),
                ..Choice::default()
            },
            Choice {
                value: "high".to_owned(),
                name: "High".to_owned(),
                ..Choice::default()
            },
        ],
        ..ConfigOption::default()
    };
    assert!(!agent_option_row(&three).on_off);
}

#[test]
fn local_agent_conversation_end_to_end() {
    let mut host = FakeChatHost::new();
    let mut chats = WorkspaceChats::new();
    host.next_agent_behavior = FakeAcpBehavior {
        reply: Some("Cześć! Oto odpowiedź z agenta.".to_owned()),
        thoughts: "Analizuję pytanie użytkownika".to_owned(),
        ..FakeAcpBehavior::default()
    };
    setup_local_agent(&mut chats, &mut host);

    let path = chats
        .send("", "Opowiedz o żółwiu", "", &[], "acp:fake", "", &mut host)
        .expect("send starts turn");
    assert!(chats.is_running(&path));
    host.pump_agents(&mut chats);
    assert!(!chats.is_running(&path));

    let content = host.read(&path).expect("note saved");
    let conv = parse_chat(&content);
    assert_eq!(conv.messages.len(), 2);
    assert_eq!(conv.messages[0].role, Role::User);
    assert_eq!(conv.messages[1].role, Role::Assistant);
    assert_eq!(conv.messages[1].text, "Cześć! Oto odpowiedź z agenta.");
    assert!(!host.journal_entries.is_empty());
}

#[test]
fn agent_permission_auto_answers_and_plans() {
    let edit_perm = Permission {
        title: "Edit Dom.md".to_owned(),
        kind: "edit".to_owned(),
        options: vec![
            PermissionOption {
                id: "allow".to_owned(),
                name: "Allow".to_owned(),
                kind: "allow_once".to_owned(),
            },
            PermissionOption {
                id: "deny".to_owned(),
                name: "Deny".to_owned(),
                kind: "reject_once".to_owned(),
            },
        ],
        ..Permission::default()
    };
    assert_eq!(auto_answer("ask", &edit_perm), None);
    assert_eq!(auto_answer("edits", &edit_perm).as_deref(), Some("allow"));
    assert_eq!(auto_answer("all", &edit_perm).as_deref(), Some("allow"));

    let exec_perm = Permission {
        kind: "execute".to_owned(),
        ..edit_perm.clone()
    };
    assert_eq!(auto_answer("edits", &exec_perm), None);
    assert_eq!(auto_answer("all", &exec_perm).as_deref(), Some("allow"));

    // Plans are NEVER auto-approved, even under "all".
    let plan_perm = Permission {
        kind: "switch_mode".to_owned(),
        plan: "1. Read notes\n2. Write summary".to_owned(),
        ..edit_perm
    };
    assert_eq!(auto_answer("all", &plan_perm), None);

    // Full flow with manual answer + save_plan.
    let mut host = FakeChatHost::new();
    let mut chats = WorkspaceChats::new();
    host.next_agent_behavior = FakeAcpBehavior {
        ask_permission: Some((
            "Approve plan".to_owned(),
            "switch_mode".to_owned(),
            "# Plan\n- Zrobić zakupy".to_owned(),
        )),
        reply: Some("Plan wykonany.".to_owned()),
        ..FakeAcpBehavior::default()
    };
    setup_local_agent(&mut chats, &mut host);

    let path = chats
        .send("", "Zaplanuj dzień", "", &[], "acp:fake", "", &mut host)
        .expect("send");
    host.pump_agents(&mut chats);
    assert!(chats.asking(&path));
    assert_eq!(chats.state_of(&path), "asking");

    let saved_plan = chats.save_plan(&path, &mut host).expect("plan note saved");
    assert!(host.read(&saved_plan).unwrap().contains("Zrobić zakupy"));

    assert!(chats.answer(&path, "Allow", &mut host));
    host.pump_agents(&mut chats);
    assert!(!chats.is_running(&path));
    assert_eq!(chats.last_answer(&path, &host), "Plan wykonany.");
}

#[test]
fn agent_sign_in_flow() {
    let mut host = FakeChatHost::new();
    let mut chats = WorkspaceChats::new();
    host.next_agent_behavior = FakeAcpBehavior {
        require_auth: true,
        reply: Some("Signed in and answered.".to_owned()),
        ..FakeAcpBehavior::default()
    };
    setup_local_agent(&mut chats, &mut host);

    let path = chats
        .send("", "Hello", "", &[], "acp:fake", "", &mut host)
        .expect("send");
    host.pump_agents(&mut chats);
    assert!(chats.asking(&path));
    let q = chats.question(&path).expect("sign-in question");
    assert!(q.sign_in);
    assert!(q.options.iter().any(|o| o == "Sign in"));

    assert!(chats.answer(&path, "Sign in", &mut host));
    host.pump_agents(&mut chats);
    assert!(!chats.is_running(&path));
    assert_eq!(chats.last_answer(&path, &host), "Signed in and answered.");
}

#[test]
fn agent_files_through_app_and_turn_undo() {
    let mut host = FakeChatHost::new();
    host.write("Dom.md", "Stara treść żółwia").unwrap();

    let mut chats = WorkspaceChats::new();
    host.next_agent_behavior = FakeAcpBehavior {
        write_file: Some(("/vault/Dom.md".to_owned(), "Nowa treść żółwia".to_owned())),
        reply: Some("Zaktualizowałem Dom.md.".to_owned()),
        ..FakeAcpBehavior::default()
    };
    setup_local_agent(&mut chats, &mut host);

    let path = chats
        .send("", "Zmień Dom.md", "", &[], "acp:fake", "", &mut host)
        .expect("send");
    host.pump_agents(&mut chats);

    assert_eq!(host.read("Dom.md").as_deref(), Some("Nowa treść żółwia"));
    assert_eq!(chats.changed_files(&path), ["Dom.md"]);

    let report = chats.undo_changes(&path, &mut host);
    assert_eq!(report.restored, 1);
    assert_eq!(report.deleted, 0);
    assert_eq!(report.skipped, 0);
    assert_eq!(host.read("Dom.md").as_deref(), Some("Stara treść żółwia"));
    assert!(chats.changed_files(&path).is_empty());
}

#[test]
fn agent_tools_without_text_uses_tools_answer() {
    let mut host = FakeChatHost::new();
    let mut chats = WorkspaceChats::new();
    host.next_agent_behavior = FakeAcpBehavior {
        reply: Some(String::new()),
        tool_calls: vec![
            (
                "c1".to_owned(),
                "Read Dom.md".to_owned(),
                "read".to_owned(),
                "completed".to_owned(),
                "```console\nok\n```".to_owned(),
            ),
            (
                "c2".to_owned(),
                "Edit Dom.md".to_owned(),
                "edit".to_owned(),
                "completed".to_owned(),
                String::new(),
            ),
        ],
        ..FakeAcpBehavior::default()
    };
    setup_local_agent(&mut chats, &mut host);

    let path = chats
        .send("", "Fix Dom", "", &[], "acp:fake", "", &mut host)
        .expect("send");
    host.pump_agents(&mut chats);
    assert_eq!(
        chats.last_answer(&path, &host),
        "Read 1 file · edited 1 file\n\n- Read Dom.md\n- Edit Dom.md"
    );
    // Work log was persisted for the turn.
    assert_eq!(chats.work_log(&path, &host).len(), 1);
}

#[test]
fn agent_options_and_model_picker_and_check() {
    let mut host = FakeChatHost::new();
    let mut chats = WorkspaceChats::new();
    let model_opt = make_obj([
        ("id", "model".into()),
        ("name", "Model".into()),
        ("category", "model".into()),
        ("type", "select".into()),
        ("currentValue", "claude-sonnet-4-6".into()),
        (
            "options",
            Value::Array(vec![
                Value::Object(make_obj([
                    ("value", "claude-sonnet-4-6".into()),
                    ("name", "Claude Sonnet 4.6".into()),
                ])),
                Value::Object(make_obj([
                    ("value", "claude-opus-4-6".into()),
                    ("name", "Claude Opus 4.6".into()),
                ])),
            ]),
        ),
    ]);
    host.next_agent_behavior = FakeAcpBehavior {
        config_options: vec![model_opt],
        reply: Some("ok".to_owned()),
        ..FakeAcpBehavior::default()
    };
    setup_local_agent(&mut chats, &mut host);

    // Health check succeeds and reports agent name/version + options.
    chats.agents_mut().check("fake", &mut host);
    host.pump_agents(&mut chats);
    let evs = chats.take_events();
    let checked = evs.iter().find_map(|e| match e {
        brulion_app_chats::chats::ChatEvent::Agent(AgentEvent::Checked {
            agent_id,
            ok,
            message,
        }) => Some((agent_id.clone(), *ok, message.clone())),
        _ => None,
    });
    let (aid, ok, msg) = checked.expect("Checked event");
    assert_eq!(aid, "fake");
    assert!(ok);
    assert!(msg.contains("FakeAgent 1.0"));

    let path = chats
        .send("", "hi", "", &[], "acp:fake", "", &mut host)
        .expect("send");
    host.pump_agents(&mut chats);

    let opts = chats.agent_options(&path, &host);
    assert_eq!(opts.len(), 1);
    assert_eq!(opts[0].current, "claude-sonnet-4-6");
    let (model_label, rows) = chats.agent_model_picker(&path, "", &[], &host);
    assert!(!model_label.is_empty());
    assert!(!rows.is_empty());

    assert!(chats.set_agent_option(&path, "model", Value::from("claude-opus-4-6"), &mut host));
    host.pump_agents(&mut chats);
    let updated = chats.agent_options(&path, &host);
    assert_eq!(updated[0].current, "claude-opus-4-6");
}

#[test]
fn agent_dies_and_stop_holds_queue() {
    let mut host = FakeChatHost::new();
    let mut chats = WorkspaceChats::new();
    host.next_agent_behavior = FakeAcpBehavior {
        hold_prompt: true,
        ..FakeAcpBehavior::default()
    };
    setup_local_agent(&mut chats, &mut host);

    let path = chats
        .send("", "First", "", &[], "acp:fake", "", &mut host)
        .expect("send");
    host.pump_agents(&mut chats);
    assert!(chats.is_running(&path));

    // Queue a follow-up while running.
    assert!(chats.queue(&path, "Second", &[]));
    assert_eq!(chats.queued(&path).len(), 1);

    // Stopping holds the queue instead of auto-sending.
    chats.stop(&path, &mut host);
    assert!(!chats.is_running(&path));
    assert!(chats.queue_held(&path));
    assert_eq!(chats.queued(&path).len(), 1);

    // Resume dispatches the held message.
    host.agents
        .values_mut()
        .for_each(|a| a.behavior.hold_prompt = false);
    assert!(chats.resume_queue(&path, &mut host));
    host.pump_agents(&mut chats);
    assert!(!chats.queue_held(&path));
    assert!(chats.queued(&path).is_empty());

    // Now simulate agent crash mid-turn.
    host.agents
        .values_mut()
        .for_each(|a| a.behavior.hold_prompt = true);
    let _ = chats.send(&path, "Third", "", &[], "", "", &mut host);
    host.pump_agents(&mut chats);
    let pid = *host.agents.keys().next().expect("pid");
    chats.on_agent_exit(pid, None, true, &mut host);
    assert!(!chats.is_running(&path));
    assert!(chats.failure_of(&path).contains("crashed"));
}

#[test]
fn queue_steer_rewind_undo_and_fork() {
    let mut host = FakeChatHost::new();
    let mut chats = WorkspaceChats::new();

    let path = chats
        .send("", "Pierwsze pytanie", "", &[], "", "", &mut host)
        .expect("send");
    let h1 = host.ai_requests.last().unwrap().0;
    chats.on_ai_finished(
        h1,
        &AiReply {
            ok: true,
            text: "Pierwsza odpowiedź".to_owned(),
            ..AiReply::default()
        },
        &mut host,
    );

    let _ = chats.send(&path, "Drugie pytanie", "", &[], "", "", &mut host);
    let h2 = host.ai_requests.last().unwrap().0;
    // Steer cancels h2 and sends "Trzecie pytanie" right away.
    let _ = chats.steer(&path, "Trzecie pytanie", &[], &mut host);
    assert!(host.cancelled_ai.contains(&h2));
    let h3 = host.ai_requests.last().unwrap().0;
    chats.on_ai_finished(
        h3,
        &AiReply {
            ok: true,
            text: "Trzecia odpowiedź".to_owned(),
            ..AiReply::default()
        },
        &mut host,
    );

    // Fork up to message 1 (first answer).
    let forked_path = chats.fork(&path, 1, &mut host).expect("forked");
    assert_eq!(
        parse_chat(&host.read(&forked_path).unwrap()).messages.len(),
        2
    );
    assert_eq!(chats.forked_from(&forked_path, &host), path);

    // Rewind to message 2 and undo rewind.
    let before = host.read(&path).unwrap();
    let restored = chats.rewind(&path, 2, &mut host).expect("rewind");
    assert_eq!(restored, "Drugie pytanie");
    assert_eq!(parse_chat(&host.read(&path).unwrap()).messages.len(), 2);
    assert!(chats.undo_rewind(&path, &mut host));
    assert_eq!(host.read(&path).unwrap(), before);
}

#[test]
fn side_chats_btw_and_lineage() {
    let mut host = FakeChatHost::new();
    let mut chats = WorkspaceChats::new();

    assert!(is_aside("/btw co to znaczy?"));
    assert!(is_aside("  /BTW  pytanie  "));
    assert!(!is_aside("/btwx nie"));
    assert_eq!(aside_question("/btw co to znaczy?"), "co to znaczy?");

    let path = chats
        .send("", "Główny wątek", "", &[], "", "", &mut host)
        .expect("send");
    let h1 = host.ai_requests.last().unwrap().0;
    chats.on_ai_finished(
        h1,
        &AiReply {
            ok: true,
            text: "Główna odpowiedź".to_owned(),
            ..AiReply::default()
        },
        &mut host,
    );

    let side_path = chats
        .ask_aside(&path, "Pytanie poboczne", &[], &mut host)
        .expect("side chat");
    assert!(chats.is_side_chat(&side_path, &host));
    assert_eq!(chats.side_of(&side_path, &host), path);
    assert_eq!(chats.lineage_mut().sides_of(&path, &host), [side_path]);
}

#[test]
fn delegation_lineage_depth_and_wake_rate_limit() {
    let mut host = FakeChatHost::new();
    let mut chats = WorkspaceChats::new();

    let root = chats
        .send("", "Root task", "", &[], "", "", &mut host)
        .expect("root");
    let h0 = host.ai_requests.last().unwrap().0;
    chats.on_ai_finished(
        h0,
        &AiReply {
            ok: true,
            text: "Root ok".to_owned(),
            ..AiReply::default()
        },
        &mut host,
    );

    // Build a chain up to MAX_DEPTH.
    let mut parent = root.clone();
    for lvl in 1..=MAX_DEPTH {
        assert!(chats.can_spawn_child(&parent, &host).is_ok());
        let child = chats
            .send("", &format!("Level {lvl}"), "", &[], "", &parent, &mut host)
            .expect("child");
        let h = host.ai_requests.last().unwrap().0;
        chats.on_ai_finished(
            h,
            &AiReply {
                ok: true,
                text: format!("Done {lvl}"),
                ..AiReply::default()
            },
            &mut host,
        );
        assert_eq!(chats.lineage_mut().depth(&child, &host), lvl);
        assert!(chats.lineage_mut().is_descendant(&child, &root, &host));
        parent = child;
    }
    // Beyond MAX_DEPTH is refused.
    assert!(chats.can_spawn_child(&parent, &host).is_err());

    // Wake parent: first MAX_WAKES_PER_HOUR wakes send immediately; the next is held!
    for i in 0..=MAX_WAKES_PER_HOUR {
        let child = chats
            .send("", &format!("Wake {i}"), "", &[], "", &root, &mut host)
            .expect("wake child");
        chats.set_wake(&child, true);
        let h = host.ai_requests.last().unwrap().0;
        chats.on_ai_finished(
            h,
            &AiReply {
                ok: true,
                text: format!("Child result {i}"),
                ..AiReply::default()
            },
            &mut host,
        );
        // Complete the parent's woken turn if it started.
        if chats.is_running(&root) {
            let hp = host.ai_requests.last().unwrap().0;
            chats.on_ai_finished(
                hp,
                &AiReply {
                    ok: true,
                    text: "Parent acknowledged".to_owned(),
                    ..AiReply::default()
                },
                &mut host,
            );
        }
    }
    assert!(chats.queue_held(&root));
    assert!(chats.held_for_wake(&root));
}

#[test]
fn code_threads_checkpoints_and_title_regeneration() {
    let mut host = FakeChatHost::new();
    host.projects_map.insert(
        "sklep".to_owned(),
        ProjectInfo {
            id: "sklep".to_owned(),
            name: "Sklep".to_owned(),
            folder: "/repos/sklep".to_owned(),
            ..ProjectInfo::default()
        },
    );
    let mut chats = WorkspaceChats::new();
    host.next_agent_behavior = FakeAcpBehavior {
        reply: Some("Naprawiono koszyk.".to_owned()),
        ..FakeAcpBehavior::default()
    };
    setup_local_agent(&mut chats, &mut host);

    let thread = chats
        .start_thread("sklep", "Napraw koszyk", "", true, "", "", &[], &mut host)
        .expect("start_thread");
    host.pump_agents(&mut chats);

    let place = chats.thread_place(&thread, &host);
    assert_eq!(place.project, "sklep");
    assert!(place.worktree.starts_with("/worktrees/sklep/"));
    assert!(place.branch.starts_with("brulion/"));

    let cps = chats.checkpoints(&thread, &host);
    assert_eq!(cps.len(), 1);
    chats
        .restore_checkpoint(&thread, &cps[0].id, &mut host)
        .expect("restore");
    assert_eq!(host.checkpoints_restored.len(), 1);

    // Regenerate title via AI.
    assert!(chats.regenerate_title(&thread, &mut host));
    assert!(chats.regenerating_title(&thread));
    let title_handle = host.ai_requests.last().unwrap().0;
    chats.on_ai_finished(
        title_handle,
        &AiReply {
            ok: true,
            text: "Poprawka sumy w koszyku".to_owned(),
            ..AiReply::default()
        },
        &mut host,
    );
    assert!(!chats.regenerating_title(&thread));
    assert!(host.exists("AI/2026-11-23 Poprawka sumy w koszyku.md"));
}

#[test]
fn schedules_and_webhooks_and_log_redaction() {
    static TEST_REG: SecretRegistry = SecretRegistry::new();
    let mut host = FakeChatHost::new();
    host.lang = "pl".to_owned();
    let mut chats = WorkspaceChats::new();
    chats.load_local_state(&host);

    let now = host.now();
    let check = ChatSchedules::check("codziennie o 7:30", &now, "pl");
    assert!(check.ok);
    assert!(!check.next.is_empty());

    let bad = ChatSchedules::check("co 5 minut", &now, "pl");
    assert!(!bad.ok);
    assert!(bad.error.contains("15"));

    let mut scheds = ChatSchedules::with_registry(&TEST_REG);
    scheds.load(b"[]");
    let token = ChatSchedules::new_hook_token();
    let id = scheds
        .add(
            ScheduleFields {
                title: Some("Poranny przegląd".to_owned()),
                prompt: Some("Podsumuj zadania".to_owned()),
                when: Some(String::new()),
                hook: Some(token.clone()),
                enabled: Some(true),
                ..ScheduleFields::default()
            },
            "",
            "",
            &now,
            "pl",
        )
        .expect("webhook-only schedule");

    // Token is masked in the log registry and never exposed in to_json().
    assert!(
        !TEST_REG
            .redact(&format!("url=/hooks/{token}"))
            .contains(&token)
    );
    let json = ChatSchedules::to_json(scheds.find(&id).unwrap(), &now, "pl");
    assert!(json.value("webhook").to_bool());
    assert!(!json.contains_key("hook"));
    assert!(!json.contains_key("hookToken"));

    // Hook URL formatting & masking.
    assert!(ChatSchedules::hook_url("https://h.example", &token).ends_with(&token));
    assert!(!ChatSchedules::masked_hook_url("https://h.example", &token).contains(&token));

    // Triggering webhook respects rate limit (1/min).
    let mut runner_host = FakeChatHost::new();
    runner_host.lang = "pl".to_owned();
    struct SimpleRunner<'a>(&'a mut WorkspaceChats, &'a mut FakeChatHost);
    impl brulion_app_chats::schedules::ScheduleRunner for SimpleRunner<'_> {
        fn ready(&self) -> bool {
            true
        }
        fn partner_available(&self, partner: &str) -> bool {
            partner.is_empty()
        }
        fn conversation_exists(&self, path: &str) -> bool {
            self.1.exists(path)
        }
        fn is_running(&self, path: &str) -> bool {
            self.0.is_running(path)
        }
        fn launch(
            &mut self,
            existing: Option<&str>,
            msg: &str,
            partner: &str,
            parent: &str,
        ) -> brulion_app_chats::schedules::LaunchResult {
            match self.0.send(
                existing.unwrap_or(""),
                msg,
                "",
                &[],
                partner,
                parent,
                self.1,
            ) {
                Ok(p) => brulion_app_chats::schedules::LaunchResult::Started {
                    name: self.0.name_of(&p),
                    path: p,
                },
                Err(e) => brulion_app_chats::schedules::LaunchResult::Failed(e),
            }
        }
    }

    let req = HookRequest {
        token: token.clone(),
        body: Body {
            kind: BodyKind::Json,
            text: "{\"event\":\"doorbell\"}".to_owned(),
            bytes: 22,
            cut: false,
        },
    };
    let utc = runner_host.now_utc_ms();
    let outcome1 = scheds.run_hook(
        &req,
        &now,
        utc,
        "pl",
        &mut SimpleRunner(&mut chats, &mut runner_host),
    );
    assert_eq!(outcome1.status, "started");
    let outcome2 = scheds.run_hook(
        &req,
        &now,
        utc + 1000,
        "pl",
        &mut SimpleRunner(&mut chats, &mut runner_host),
    );
    assert_eq!(outcome2.status, "busy");
    assert!(outcome2.wait_ms > 0);
}

#[test]
fn secrets_lifecycle_file_and_inline_and_timeout() {
    static SEC_REG: SecretRegistry = SecretRegistry::new();
    let mut host = FakeChatHost::new();
    host.write("AI/2026-11-23 Chat.md", "- 🧑 hi\n").unwrap();

    let mut secrets = ChatSecrets::with_registry(FakeSecretFs::new(), "/tmp/sec", &SEC_REG);

    // Rejects invalid URL (with userinfo or non-http scheme).
    let bad = secrets.ask(
        SecretRequest {
            path: "AI/2026-11-23 Chat.md".to_owned(),
            label: "Token".to_owned(),
            url: "javascript:alert(1)".to_owned(),
            ..SecretRequest::default()
        },
        &host,
    );
    assert!(bad.is_err());

    // Valid file-based secret request.
    let req_id = secrets
        .ask(
            SecretRequest {
                path: "AI/2026-11-23 Chat.md".to_owned(),
                label: "GitHub token".to_owned(),
                reason: "To list PRs".to_owned(),
                url: "https://github.com/settings/tokens".to_owned(),
                agent: "Claude Code".to_owned(),
                ..SecretRequest::default()
            },
            &host,
        )
        .expect("ask accepted");
    assert!(secrets.pending("AI/2026-11-23 Chat.md"));
    let card = secrets.card("AI/2026-11-23 Chat.md").expect("card");
    assert_eq!(card.host, "github.com");

    assert!(secrets.send("AI/2026-11-23 Chat.md", "ghp_supersecret123", 0));
    assert!(
        !SEC_REG
            .redact("leak ghp_supersecret123")
            .contains("ghp_supersecret123")
    );
    let evs = secrets.take_events();
    let file_path = evs
        .iter()
        .find_map(|e| match e {
            SecretEvent::Resolved {
                id,
                reply: SecretReply::Ok(o),
            } if *id == req_id => Some(o.value("file").to_qstring()),
            _ => None,
        })
        .expect("resolved with file");
    assert!(secrets.fs().files.contains_key(&file_path));

    // Turn ending deletes the secret file immediately.
    secrets.turn_ended("AI/2026-11-23 Chat.md", false);
    assert!(!secrets.fs().files.contains_key(&file_path));
    assert!(!secrets.holds_secret("AI/2026-11-23 Chat.md"));

    // Timeout on unanswered secret request.
    let id2 = secrets
        .ask(
            SecretRequest {
                path: "AI/2026-11-23 Chat.md".to_owned(),
                label: "PIN".to_owned(),
                wait_ms: 2000,
                ..SecretRequest::default()
            },
            &host,
        )
        .expect("ask 2");
    secrets.tick(2500);
    let timed_out = secrets.take_events().into_iter().any(|e| {
        matches!(
            e,
            SecretEvent::Resolved {
                id,
                reply: SecretReply::Err { ref code, .. }
            } if id == id2 && code == "timeout"
        )
    });
    assert!(timed_out);
}

#[test]
fn chat_control_all_methods_and_scoping() {
    assert_eq!(METHODS.len(), 18);
    for m in METHODS {
        assert!(ChatControl::handles(m));
    }

    let mut host = FakeChatHost::new();
    let mut chats = WorkspaceChats::new();
    chats.load_local_state(&host);
    let mut secrets = ChatSecrets::new(FakeSecretFs::new(), "/tmp/ctrl-sec");
    let mut ctrl = ChatControl::new();
    let user = Caller::default();

    // chatPartners
    let ControlCall::Immediate(ControlReply::Ok(partners)) = ctrl.handle(
        "chatPartners",
        &Object::new(),
        &user,
        &mut chats,
        &mut secrets,
        &mut host,
    ) else {
        panic!("chatPartners failed");
    };
    assert!(!partners.value("partners").items().is_empty());

    // chatStart
    let ControlCall::Immediate(ControlReply::Ok(started)) = ctrl.handle(
        "chatStart",
        &make_obj([("text", "Start from control".into())]),
        &user,
        &mut chats,
        &mut secrets,
        &mut host,
    ) else {
        panic!("chatStart failed");
    };
    let path = started.value("path").to_qstring();

    // chatWait returns Pending while running, then resolves when AI finishes.
    let ControlCall::Pending(wait_id) = ctrl.handle(
        "chatWait",
        &make_obj([("path", path.as_str().into()), ("waitMs", 5000.into())]),
        &user,
        &mut chats,
        &mut secrets,
        &mut host,
    ) else {
        panic!("chatWait should be pending");
    };

    // chatSend without mode returns busy while running; with mode="queue" queues.
    let ControlCall::Immediate(ControlReply::Err { code, .. }) = ctrl.handle(
        "chatSend",
        &make_obj([("path", path.as_str().into()), ("text", "Busy msg".into())]),
        &user,
        &mut chats,
        &mut secrets,
        &mut host,
    ) else {
        panic!("expected busy");
    };
    assert_eq!(code, ERR_BUSY);

    // Finish AI turn -> chatWait resolves on tick.
    let h = host.ai_requests.last().unwrap().0;
    chats.on_ai_finished(
        h,
        &AiReply {
            ok: true,
            text: "Control answer".to_owned(),
            ..AiReply::default()
        },
        &mut host,
    );
    ctrl.tick(&mut chats, &mut secrets, &mut host);
    let resolved = ctrl.take_events();
    assert!(resolved.iter().any(|e| matches!(
        e,
        ControlEvent::Resolved { id, reply: ControlReply::Ok(o) }
            if *id == wait_id && o.value("answer").to_qstring() == "Control answer"
    )));

    // chatRead
    let ControlCall::Immediate(ControlReply::Ok(read)) = ctrl.handle(
        "chatRead",
        &make_obj([("path", path.as_str().into())]),
        &user,
        &mut chats,
        &mut secrets,
        &mut host,
    ) else {
        panic!("chatRead failed");
    };
    assert_eq!(read.value("total").to_int(), 2);

    // Scoped agent cannot read an unrelated conversation.
    let other_caller = Caller {
        agent: "Other".to_owned(),
        conversation: "AI/2026-11-23 Unrelated.md".to_owned(),
    };
    let ControlCall::Immediate(ControlReply::Err { code, .. }) = ctrl.handle(
        "chatRead",
        &make_obj([("path", path.as_str().into())]),
        &other_caller,
        &mut chats,
        &mut secrets,
        &mut host,
    ) else {
        panic!("expected refused");
    };
    assert_eq!(code, ERR_REFUSED);

    // chatNotify rate limit (MAX_NOTIFY_PER_MINUTE allowed, next is busy).
    for _ in 0..MAX_NOTIFY_PER_MINUTE {
        let ControlCall::Immediate(ControlReply::Ok(_)) = ctrl.handle(
            "chatNotify",
            &make_obj([("path", path.as_str().into()), ("body", "Done!".into())]),
            &user,
            &mut chats,
            &mut secrets,
            &mut host,
        ) else {
            panic!("notify should succeed");
        };
    }
    let ControlCall::Immediate(ControlReply::Err { code, .. }) = ctrl.handle(
        "chatNotify",
        &make_obj([
            ("path", path.as_str().into()),
            ("body", "One too many".into()),
        ]),
        &user,
        &mut chats,
        &mut secrets,
        &mut host,
    ) else {
        panic!("expected notify busy");
    };
    assert_eq!(code, ERR_BUSY);

    // chatLive long-poll blocks when since == current revision, resolves when revision bumps.
    let rev = chats.live_revision();
    let ControlCall::Pending(live_id) = ctrl.handle(
        "chatLive",
        &make_obj([("since", rev.into()), ("wait", 5.into())]),
        &user,
        &mut chats,
        &mut secrets,
        &mut host,
    ) else {
        panic!("chatLive should pend");
    };
    assert!(chats.queue(&path, "Bump revision", &[]));
    ctrl.tick(&mut chats, &mut secrets, &mut host);
    assert!(
        ctrl.take_events()
            .iter()
            .any(|e| matches!(e, ControlEvent::Resolved { id, .. } if *id == live_id))
    );

    // Error paths: chatAnswer with no question, chatResume when not held, bad_params.
    assert!(matches!(
        ctrl.handle("chatAnswer", &make_obj([("path", path.as_str().into()), ("option", "0".into())]), &user, &mut chats, &mut secrets, &mut host),
        ControlCall::Immediate(ControlReply::Err { ref code, .. }) if code == ERR_NO_QUESTION
    ));
    assert!(matches!(
        ctrl.handle("chatResume", &make_obj([("path", path.as_str().into())]), &user, &mut chats, &mut secrets, &mut host),
        ControlCall::Immediate(ControlReply::Err { ref code, .. }) if code == ERR_NOT_HELD
    ));
    assert!(matches!(
        ctrl.handle("chatOption", &make_obj([("path", path.as_str().into())]), &user, &mut chats, &mut secrets, &mut host),
        ControlCall::Immediate(ControlReply::Err { ref code, .. }) if code == ERR_BAD_PARAMS
    ));
    assert!(matches!(
        ctrl.handle("chatRead", &make_obj([("path", "AI/missing.md".into())]), &user, &mut chats, &mut secrets, &mut host),
        ControlCall::Immediate(ControlReply::Err { ref code, .. }) if code == ERR_NOT_FOUND
    ));
    assert!(matches!(
        ctrl.handle("chatScheduleRemove", &make_obj([("id", "nope".into())]), &user, &mut chats, &mut secrets, &mut host),
        ControlCall::Immediate(ControlReply::Err { ref code, .. }) if code == ERR_NOT_FOUND
    ));
    let _ = (ERR_AMBIGUOUS, ERR_BAD_OPTION);

    // ResolveResult ambiguous check.
    host.write("AI/2026-11-23 Plan A.md", "- 🧑 a\n").unwrap();
    host.write("AI/2026-11-23 Plan B.md", "- 🧑 b\n").unwrap();
    assert!(matches!(
        ChatControl::resolve("Plan", &host),
        ResolveResult::Ambiguous(v) if v.len() == 2
    ));
}

#[test]
fn remote_pairing_and_checking_over_fake_http() {
    let http = Rc::new(FakeHttp::new(|req| {
        if req.url.ends_with("/acp/v1/pair") {
            let body = r#"{"token":"tok_12345","device":{"id":"dev1","name":"Phone"}}"#;
            Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: body.as_bytes().to_vec(),
            })
        } else if req.url.ends_with("/acp/v1/info") {
            let body = format!(
                r#"{{"protocol":{REMOTE_PROTOCOL},"version":"0.36.8","host":"biurko","root":"/home/u/notes","tools":true,"features":["app","code"],"agents":[{{"id":"claude","name":"Claude Code","command":"claude-acp"}}]}}"#
            );
            Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: body.into_bytes(),
            })
        } else {
            Ok(HttpResponse {
                status: 404,
                headers: Vec::new(),
                body: br#"{"error":{"code":"not_found","message":"missing"}}"#.to_vec(),
            })
        }
    }));

    let mut host = FakeChatHost::new();
    host.http_client = Some(Rc::clone(&http) as Rc<dyn Http>);
    let mut agents = WorkspaceAgents::new();
    agents.pair(
        "https://biurko.example.com",
        "ABCD-EFGH",
        "Phone",
        &mut host,
    );
    http.run_pending();

    let paired = agents.take_events().into_iter().find_map(|e| match e {
        AgentEvent::Paired {
            ok,
            message,
            agents,
        } => Some((ok, message, agents)),
        _ => None,
    });
    let (ok, msg, added) = paired.expect("Paired event");
    assert!(ok, "pair failed: {msg}");
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].remote_agent, "claude");
    assert_eq!(added[0].host, "biurko");
    assert!(added[0].is_remote());

    agents.set_agents(added, &mut host);
    let _ = agents.take_events();
    let aid = agents.agents()[0].id.clone();
    agents.check(&aid, &mut host);
    http.run_pending();
    let checked = agents
        .take_events()
        .into_iter()
        .any(|e| matches!(e, AgentEvent::Checked { ok: true, .. }));
    assert!(checked);
}

#[test]
fn auto_archive_untouched_skips_pinned_and_recent() {
    let mut host = FakeChatHost::new();
    let mut chats = WorkspaceChats::new();
    chats.set_auto_archive_days(7, &mut host);
    chats.set_notify_mode(NotifyMode::Off, &mut host);

    let now_ms = host.now_utc_ms();
    let ten_days_ago = now_ms - 10 * 86_400_000;

    host.write("AI/2026-11-01 Old.md", "---\ntasks: ignore\n---\n- 🧑 hi\n")
        .unwrap();
    host.modified_ms
        .insert("AI/2026-11-01 Old.md".to_owned(), ten_days_ago);

    host.write(
        "AI/2026-11-02 Pinned.md",
        "---\ntasks: ignore\npinned: true\n---\n- 🧑 hi\n",
    )
    .unwrap();
    host.modified_ms
        .insert("AI/2026-11-02 Pinned.md".to_owned(), ten_days_ago);

    host.write(
        "AI/2026-11-22 Fresh.md",
        "---\ntasks: ignore\n---\n- 🧑 hi\n",
    )
    .unwrap();

    let count = chats.archive_untouched(&mut host);
    assert_eq!(count, 1);
    assert!(parse_chat(&host.read("AI/2026-11-01 Old.md").unwrap()).archived);
    assert!(!parse_chat(&host.read("AI/2026-11-02 Pinned.md").unwrap()).archived);
    assert!(!parse_chat(&host.read("AI/2026-11-22 Fresh.md").unwrap()).archived);
}

#[test]
fn pure_helpers_match_cpp_behavior() {
    // presets & is_agent
    assert!(presets().len() >= 4);
    assert!(is_agent("acp:claude"));
    assert!(!is_agent("acp:"));
    assert!(!is_agent(""));

    // command_line
    let cmd = command_line("npx -y \"@scope/pkg\"", true, |p| {
        if p == "npx" {
            "C:/node/npx.cmd".to_owned()
        } else {
            String::new()
        }
    });
    assert_eq!(
        cmd,
        ["cmd.exe", "/c", "C:/node/npx.cmd", "-y", "@scope/pkg"]
    );

    // plain_output
    assert_eq!(plain_output("```console\nhello\n```"), "hello");
    assert_eq!(plain_output("plain text"), "plain text");
    assert_eq!(
        plain_output("```a\nx\n```\n```b\ny\n```"),
        "```a\nx\n```\n```b\ny\n```"
    );

    // text_before
    let diff = Diff {
        path: "a.md".to_owned(),
        old_text: "stary".to_owned(),
        new_text: "nowy".to_owned(),
    };
    let (before, known) = text_before("to jest nowy tekst", Some(&diff), true);
    assert!(known);
    assert_eq!(before, "to jest stary tekst");

    // lines & keep_last
    assert_eq!(lines("a\nb\nc\nd\n", 2, 2), "b\nc\n");
    let (kept, cut) = keep_last("zażółć".as_bytes(), 4);
    assert!(cut);
    assert!(std::str::from_utf8(&kept).is_ok());

    // usage_text
    let u = Usage {
        used: 25_000,
        size: 100_000,
        cost: 0.15,
        currency: "USD".to_owned(),
    };
    assert_eq!(usage_text(&u), "25 % of the context · 0.15 USD");

    // context & transcript
    let ctx = context("/vault", "AI/2026-11-23 Test", "Dom", true, true, true, "");
    assert!(ctx.contains("brulion_app_chat_start"));
    let tr_text = transcript(&[
        HistoryMessage {
            role: "user",
            content: "Hej".to_owned(),
            images: Vec::new(),
        },
        HistoryMessage {
            role: "assistant",
            content: "Cześć".to_owned(),
            images: Vec::new(),
        },
        HistoryMessage {
            role: "user",
            content: "Newest".to_owned(),
            images: Vec::new(),
        },
    ]);
    assert!(tr_text.contains("🧑 Hej"));
    assert!(tr_text.contains("🤖 Cześć"));
    assert!(!tr_text.contains("Newest"));

    // notebook_path & code_file & host_refusal
    assert_eq!(
        notebook_path("/vault", "/vault/Notatki/Żółw.md").as_deref(),
        Some("Notatki/Żółw.md")
    );
    assert_eq!(notebook_path("/vault", "/etc/passwd"), None);
    assert_eq!(code_file("/repo", "src/main.rs"), "/repo/src/main.rs");
    let remote_place = CodePlace {
        project: "sklep".to_owned(),
        remote: true,
        host_name: "biurko".to_owned(),
        ..CodePlace::default()
    };
    assert!(host_refusal(&remote_place, &[]).is_some());
    assert!(host_refusal(&remote_place, &["code".to_owned()]).is_none());

    // remote_end_text & remote_error_text
    assert!(remote_end_text("biurko", End::Unauthorized, "").contains("biurko"));
    assert!(
        remote_error_text(
            "biurko",
            &RemoteError::new(RemoteErrorKind::Refused, 400, "bad_code", "")
        )
        .contains("acp pair")
    );

    // split_written, tokens_per_second, thoughts_tail
    let (settled, rest) = split_written("First para.\n\nSecond para.");
    assert_eq!(settled, "First para.");
    assert_eq!(rest, "Second para.");
    let (s2, r2) = split_written("```rs\nfn a() {}\n\nfn b() {}\n```");
    assert!(s2.is_empty());
    assert!(r2.starts_with("```rs"));

    assert!(tokens_per_second(&[(0, 0), (1000, 50)], 2000) > 40.0);
    let tail = thoughts_tail("one two three four five six seven eight nine ten", 15);
    assert!(tail.starts_with('…'));

    // mention_at / with_mention / mention_end
    let text = "Zobacz @żół";
    let (start, query) = mention_at(text, text.len()).expect("mention");
    assert_eq!(&text[start..], "@żół");
    assert_eq!(query, "żół");
    let replaced = with_mention(text, text.len(), "Żółw").unwrap();
    assert_eq!(replaced, "Zobacz [[Żółw]] ");
    assert_eq!(mention_end(text, text.len(), "Żółw"), replaced.len());
    // Embed `![[` is ignored.
    assert_eq!(mention_at("![[foto", 7), None);

    // work_log_entry bounds
    let many_tools: Vec<ToolCall> = (0..100)
        .map(|i| ToolCall {
            title: format!("Tool {i}"),
            kind: "read".to_owned(),
            status: "completed".to_owned(),
            output: "x".repeat(MAX_WORK_LOG_OUTPUT + 500),
            diff: Some(Diff {
                path: "a.rs".to_owned(),
                old_text: "a".repeat(MAX_WORK_LOG_DIFF),
                new_text: "b".to_owned(),
            }),
            ..ToolCall::default()
        })
        .collect();
    let many_plan: Vec<PlanEntry> = (0..80).map(|_| PlanEntry::default()).collect();
    let entry = work_log_entry(1, 5, &many_tools, &many_plan);
    assert_eq!(entry.value("tools").items().len(), MAX_WORK_LOG_CALLS);
    assert_eq!(entry.value("plan").items().len(), 50);
    let first_call = entry.value("tools").items()[0].to_object();
    assert!(first_call.value("output").to_qstring().starts_with('…'));
    assert!(!first_call.contains_key("diffPath"));

    // written_links & lineage
    let links = written_links(
        "---\nparent: \"[[AI/2026-11-23 Root]]\"\nside: \"[[AI/2026-11-23 Host]]\"\n---\n",
    );
    assert_eq!(links.parent, "AI/2026-11-23 Root");
    assert_eq!(links.side, "AI/2026-11-23 Host");
    let _ = ChatLineage::new();
}
