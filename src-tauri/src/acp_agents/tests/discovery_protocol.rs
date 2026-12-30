use std::collections::VecDeque;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};

use brulion_acp::{Block, Client, ClientEvent, LineSink, TurnInput};

use crate::acp_agents::discovery::{
    build_local_mcp_servers, discover_agents_in_dirs, split_acp_command,
    split_acp_command_for_platform, standard_search_dirs,
};
use crate::acp_agents::dto::AcpCapabilitiesDto;
use crate::acp_agents::runtime::AcpAgentsRuntime;
use crate::acp_agents::session::{
    AcpSessionHandle, AcpSessionSnapshot, choose_permission_option, permission_to_dto,
    session_info_to_dto, turn_state_to_activity_dto,
};
use crate::paths::PersistedAcpAgentConfig;

#[test]
fn acp_client_protocol_handshake_prompt_and_permission_flow() {
    let sent_lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sent_ref = Arc::clone(&sent_lines);
    let sink: LineSink = Box::new(move |bytes: &[u8]| {
        sent_ref
            .lock()
            .unwrap()
            .push(String::from_utf8_lossy(bytes).into_owned());
    });

    let mut client = Client::new(sink, "0.40.0");
    client.open(
        "conv-1",
        TurnInput {
            cwd: "/tmp/demo".to_owned(),
            ..TurnInput::default()
        },
    );
    assert_eq!(sent_lines.lock().unwrap().len(), 1);
    assert!(sent_lines.lock().unwrap()[0].contains("\"method\":\"initialize\""));

    // Reply to initialize (id 1) -> client requests session/new (id 2).
    client.received(
            br#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentInfo":{"name":"mock-acp","title":"Mock ACP","version":"1.0"},"agentCapabilities":{"promptCapabilities":{"image":true,"embeddedContext":true}}}}"#,
        );
    client.received(b"\n");
    assert!(client.ready());
    assert_eq!(client.agent_name(), "Mock ACP");
    assert!(sent_lines.lock().unwrap()[1].contains("\"method\":\"session/new\""));

    // Reply to session/new (id 2) -> emits SessionStarted + Opened.
    client.received(br#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s_mock_1"}}"#);
    client.received(b"\n");
    let open_events = client.take_events();
    assert!(
        open_events
            .iter()
            .any(|e| matches!(e, ClientEvent::Opened { key } if key == "conv-1"))
    );

    // Send a prompt -> agent streams text, asks permission, receives answer, finishes turn.
    let block = Block::text_block("Run cargo check");
    assert!(client.prompt(
        "conv-1",
        TurnInput {
            cwd: "/tmp/demo".to_owned(),
            first_prompt: vec![block.clone()],
            prompt: vec![block],
            turn_id: "t_1".to_owned(),
            ..TurnInput::default()
        },
    ));

    client.received(
            br#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s_mock_1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Checking workspace..."}}}}"#,
        );
    client.received(b"\n");
    client.received(
            br#"{"jsonrpc":"2.0","id":99,"method":"session/request_permission","params":{"sessionId":"s_mock_1","toolCall":{"toolCallId":"tc_1","title":"Run git status","kind":"execute"},"options":[{"optionId":"allow_once","name":"Allow once","kind":"allow_once"},{"optionId":"reject_once","name":"Reject","kind":"reject_once"}]}}"#,
        );
    client.received(b"\n");

    let mid_events = client.take_events();
    assert!(mid_events.iter().any(|e| matches!(
        e,
        ClientEvent::Progress { text, .. } if text == "Checking workspace..."
    )));
    let asked_perm = mid_events.iter().find_map(|e| match e {
        ClientEvent::PermissionAsked { permission, .. } => Some(permission.clone()),
        _ => None,
    });
    let perm = asked_perm.expect("permission asked event");
    let dto = permission_to_dto("perm_1".to_owned(), &perm);
    let chosen = choose_permission_option(&dto, true, None);
    assert_eq!(chosen, "allow_once");

    client.answer("conv-1", &chosen);
    let last_sent: serde_json::Value =
        serde_json::from_str(sent_lines.lock().unwrap().last().unwrap()).unwrap();
    assert_eq!(last_sent["result"]["outcome"]["optionId"], "allow_once");

    // Reply to session/prompt (id 3) -> Finished.
    client.received(br#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#);
    client.received(b"\n");
    let end_events = client.take_events();
    assert!(end_events.iter().any(|e| matches!(
        e,
        ClientEvent::Finished { text, stop_reason, .. }
            if text == "Checking workspace..." && stop_reason == "end_turn"
    )));
}

#[test]
fn antigravity_discovery_gemini_flag_claude_codex_adapters_and_command_splitting() {
    let dir = tempfile::tempdir().unwrap();
    let bin_dir = dir.path().join("bin");
    fs::create_dir_all(&bin_dir).unwrap();

    let make_exec = |name: &str| {
        let p = bin_dir.join(name);
        fs::write(&p, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p
    };

    // 1. standard_search_dirs includes ~/.antigravity/antigravity/bin.
    let search_dirs = standard_search_dirs("/home/alice");
    assert!(
        search_dirs.contains(&PathBuf::from("/home/alice/.antigravity/antigravity/bin")),
        "expected ~/.antigravity/antigravity/bin in search dirs"
    );

    // 2. Discover Antigravity (`agy acp`), Gemini (`--acp`), bare `claude` without `npx`,
    // and custom agent with multi-word command string.
    make_exec("agy");
    make_exec("gemini");
    make_exec("claude");
    let custom = vec![PersistedAcpAgentConfig {
        id: "my-custom".to_owned(),
        name: "Custom Agent".to_owned(),
        command: "agy acp --verbose".to_owned(),
        args: vec!["--extra".to_owned()],
    }];
    let agents = discover_agents_in_dirs(std::slice::from_ref(&bin_dir), &custom);

    let agy = agents
        .iter()
        .find(|a| a.id == "antigravity")
        .expect("antigravity preset");
    assert_eq!(agy.name, "Antigravity");
    assert_eq!(agy.command, "agy");
    assert_eq!(agy.args, vec!["acp"]);
    assert!(agy.installed);

    let gemini = agents
        .iter()
        .find(|a| a.id == "gemini")
        .expect("gemini preset");
    assert_eq!(gemini.args, vec!["--acp"]);
    assert!(gemini.installed);

    // Bare `claude` without `claude-agent-acp` or `npx` must NOT falsely report installed
    // and must include an explanatory note.
    let claude_no_npx = agents
        .iter()
        .find(|a| a.id == "claude")
        .expect("claude preset");
    assert!(!claude_no_npx.installed);
    assert!(claude_no_npx.note.as_deref().unwrap_or("").contains("ACP"));

    // Custom command with inline args splits cleanly.
    let custom_info = agents
        .iter()
        .find(|a| a.id == "my-custom")
        .expect("custom agent");
    assert!(custom_info.installed);
    assert_eq!(custom_info.command, "agy");
    assert_eq!(custom_info.args, vec!["acp", "--verbose", "--extra"]);

    // 3. When `npx` IS present alongside bare `claude` / `codex`, resolve through npx adapter.
    make_exec("npx");
    make_exec("codex");
    let with_npx = discover_agents_in_dirs(std::slice::from_ref(&bin_dir), &[]);
    let claude_npx = with_npx.iter().find(|a| a.id == "claude").unwrap();
    assert!(claude_npx.installed);
    assert_eq!(claude_npx.command, "npx");
    assert_eq!(
        claude_npx.args,
        vec!["-y", "@agentclientprotocol/claude-agent-acp"]
    );
    let codex_npx = with_npx.iter().find(|a| a.id == "codex").unwrap();
    assert!(codex_npx.installed);
    assert_eq!(codex_npx.command, "npx");
    assert_eq!(codex_npx.args, vec!["-y", "@agentclientprotocol/codex-acp"]);

    // 4. Dedicated `claude-agent-acp` / `codex-acp` takes priority over bare CLI + npx.
    make_exec("claude-agent-acp");
    make_exec("codex-acp");
    let with_adapters = discover_agents_in_dirs(std::slice::from_ref(&bin_dir), &[]);
    let claude_direct = with_adapters.iter().find(|a| a.id == "claude").unwrap();
    assert!(claude_direct.installed);
    assert_eq!(claude_direct.command, "claude-agent-acp");
    assert!(claude_direct.args.is_empty());
    let codex_direct = with_adapters.iter().find(|a| a.id == "codex").unwrap();
    assert!(codex_direct.installed);
    assert_eq!(codex_direct.command, "codex-acp");

    // 5. Shell-quote-aware custom command splitting.
    assert_eq!(
        split_acp_command("node '/path/with spaces/fake-agent.mjs' --flag \"hello \\\"world\\\"\"")
            .unwrap(),
        vec![
            "node",
            "/path/with spaces/fake-agent.mjs",
            "--flag",
            "hello \"world\""
        ]
    );
    assert_eq!(split_acp_command("agy acp").unwrap(), vec!["agy", "acp"]);
    assert!(split_acp_command("node 'unclosed").is_err());
    assert!(split_acp_command("node\0arg").is_err());
}

#[test]
fn split_acp_command_preserves_windows_backslashes_and_direct_paths_with_spaces() {
    // Unquoted Windows executable path (e.g. Node.js on GitHub Actions windows-2022).
    assert_eq!(
        split_acp_command_for_platform(
            r"C:\hostedtoolcache\windows\node\22.24.0\x64\node.exe",
            true
        )
        .unwrap(),
        vec![r"C:\hostedtoolcache\windows\node\22.24.0\x64\node.exe"]
    );

    // Unquoted Polish UTF-8 Windows path with arguments and escaped quotes.
    assert_eq!(
        split_acp_command_for_platform(
            r#"D:\Narzędzia\Żółć\agent.exe --acp --label "zażółć \"gęślą\"""#,
            true
        )
        .unwrap(),
        vec![
            r"D:\Narzędzia\Żółć\agent.exe",
            "--acp",
            "--label",
            r#"zażółć "gęślą""#,
        ]
    );

    // UNC paths (both unquoted and double-quoted) and trailing escaped backslash before quote.
    assert_eq!(
        split_acp_command_for_platform(r#"\\server\share\agent.exe "\\server\share\dir\\""#, true)
            .unwrap(),
        vec![r"\\server\share\agent.exe", r"\\server\share\dir\"]
    );

    // Double-quoted path with spaces on Windows.
    assert_eq!(
        split_acp_command_for_platform(
            r#""C:\Program Files\Node\node.exe" "C:\Users\Żółć\echo.mjs""#,
            true
        )
        .unwrap(),
        vec![r"C:\Program Files\Node\node.exe", r"C:\Users\Żółć\echo.mjs"]
    );

    // Unix keeps POSIX backslash escaping outside quotes.
    assert_eq!(
        split_acp_command_for_platform(r"/usr/bin/my\ agent --flag", false).unwrap(),
        vec!["/usr/bin/my agent", "--flag"]
    );

    // Direct executable path containing spaces in `custom.command` (stored alongside `custom.args`)
    // resolves cleanly without being broken on whitespace.
    let tmp = tempfile::tempdir().unwrap();
    let spaced_dir = tmp.path().join("Narzędzia z spacją");
    fs::create_dir_all(&spaced_dir).unwrap();
    let fake_bin = spaced_dir.join("echo-agent");
    fs::write(&fake_bin, "#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    fs::set_permissions(&fake_bin, fs::Permissions::from_mode(0o755)).unwrap();

    let custom = vec![PersistedAcpAgentConfig {
        id: "spaced".to_owned(),
        name: "Spaced Agent".to_owned(),
        command: fake_bin.to_string_lossy().into_owned(),
        args: vec!["--acp".to_owned()],
    }];
    let discovered = discover_agents_in_dirs(&[], &custom);
    let spaced = discovered.iter().find(|a| a.id == "spaced").unwrap();
    assert!(
        spaced.installed,
        "direct executable path with spaces should resolve: {spaced:?}"
    );
    assert_eq!(
        spaced.resolved_path.as_deref(),
        Some(fake_bin.to_string_lossy().as_ref())
    );
    assert_eq!(spaced.args, vec!["--acp"]);
}

#[test]
fn rich_acp_session_and_activity_events_mcp_wiring_and_error_summary_pruning() {
    let sent_lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sent_ref = Arc::clone(&sent_lines);
    let sink: LineSink = Box::new(move |bytes: &[u8]| {
        sent_ref
            .lock()
            .unwrap()
            .push(String::from_utf8_lossy(bytes).into_owned());
    });

    let mcp = build_local_mcp_servers(
        Some(Path::new("/usr/bin/brulion-cli")),
        Some("/vault"),
        true,
    );
    assert_eq!(mcp.len(), 1);
    assert_eq!(mcp[0].name, "brulion");
    assert_eq!(mcp[0].args, vec!["mcp", "--vault", "/vault"]);
    assert!(build_local_mcp_servers(None, Some("/vault"), true).is_empty());
    assert!(
        build_local_mcp_servers(
            Some(Path::new("/usr/bin/brulion-cli")),
            Some("/vault"),
            false
        )
        .is_empty()
    );

    let mut client = Client::new(sink, "0.46.2");
    client.open(
        "conv-rich",
        TurnInput {
            cwd: "/tmp/demo".to_owned(),
            mcp_servers: mcp,
            ..TurnInput::default()
        },
    );
    client.received(
            br#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentInfo":{"name":"antigravity","title":"Antigravity","version":"2.0"},"agentCapabilities":{}}}"#,
        );
    client.received(b"\n");
    let sent = sent_lines.lock().unwrap().clone();
    assert!(
        sent.iter()
            .any(|l| l.contains("\"mcpServers\"") && l.contains("\"brulion\"")),
        "session/new should include Brulion MCP server: {sent:?}"
    );

    // session/new returns models, modes, and configOptions -> SessionChanged.
    client.received(
            br#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s_rich","modes":{"currentModeId":"code","availableModes":[{"id":"code","name":"Code"},{"id":"plan","name":"Plan"}]},"models":{"currentModelId":"gemini-2.5-pro","availableModels":[{"modelId":"gemini-2.5-pro","name":"Gemini 2.5 Pro"}]}}}"#,
        );
    client.received(b"\n");
    client.received(
            br#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s_rich","update":{"sessionUpdate":"available_commands_update","availableCommands":[{"name":"review","description":"Review changes"}]}}}"#,
        );
    client.received(b"\n");
    let sess_events = client.take_events();
    assert!(
        sess_events
            .iter()
            .any(|e| matches!(e, ClientEvent::SessionChanged { key } if key == "conv-rich"))
    );
    let sess_dto = session_info_to_dto(&client.session("conv-rich"));
    assert!(sess_dto.options.iter().any(|o| o.category == "model"));
    assert!(sess_dto.options.iter().any(|o| o.category == "mode"));
    assert!(sess_dto.commands.iter().any(|c| c.name == "review"));

    // Send a prompt and emit tool_call + diff + plan -> ActivityChanged.
    let block = Block::text_block("Refactor");
    assert!(client.prompt(
        "conv-rich",
        TurnInput {
            cwd: "/tmp/demo".to_owned(),
            first_prompt: vec![block.clone()],
            prompt: vec![block],
            turn_id: "t_rich".to_owned(),
            ..TurnInput::default()
        }
    ));
    client.received(
            br#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s_rich","update":{"sessionUpdate":"tool_call","toolCallId":"tc_edit","title":"Edit main.rs","kind":"edit","status":"in_progress","content":[{"type":"diff","path":"src/main.rs","oldText":"old","newText":"new"}]}}}"#,
        );
    client.received(b"\n");
    client.received(
            br#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s_rich","update":{"sessionUpdate":"plan","entries":[{"content":"Update handler","status":"in_progress","priority":"high"}]}}}"#,
        );
    client.received(b"\n");
    let act_events = client.take_events();
    assert!(
        act_events
            .iter()
            .any(|e| matches!(e, ClientEvent::ActivityChanged { key } if key == "conv-rich"))
    );
    let act_dto = turn_state_to_activity_dto(client.turn("conv-rich").expect("active turn"));
    assert_eq!(act_dto.tools.len(), 1);
    assert_eq!(act_dto.tools[0].title, "Edit main.rs");
    assert_eq!(act_dto.tools[0].kind, "edit");
    assert_eq!(
        act_dto.tools[0].diff.as_ref().map(|d| d.path.as_str()),
        Some("src/main.rs")
    );
    assert_eq!(act_dto.plan.len(), 1);
    assert_eq!(act_dto.plan[0].content, "Update handler");

    // Error sessions must NOT be counted in active_session_summary, and stay: their agents still run.
    let runtime = AcpAgentsRuntime::with_paths(None, None, None);
    let (tx, _rx) = mpsc::channel();
    let err_snap = Arc::new(Mutex::new(AcpSessionSnapshot {
        session_id: "acp_err".to_owned(),
        agent_id: "antigravity".to_owned(),
        agent_name: "Antigravity".to_owned(),
        working_dir: "/tmp".to_owned(),
        project: String::new(),
        branch: String::new(),
        status: "error".to_owned(),
        notes_access: false,
        acp_session_id: String::new(),
        capabilities: AcpCapabilitiesDto::default(),
        messages: Vec::new(),
        pending_approvals: Vec::new(),
        events: Vec::new(),
        session_info: None,
        activity: None,
        last_stderr: None,
        error: Some("boom".to_owned()),
        ended_at_ms: None,
        queued_prompts: VecDeque::new(),
        queue_held: false,
        conversation_ended: false,
        kept_prompts: Vec::new(),
    }));
    runtime.sessions.lock().unwrap().insert(
        "acp_err".to_owned(),
        Arc::new(AcpSessionHandle {
            snapshot: err_snap,
            tx: Mutex::new(tx),
            child: Arc::new(Mutex::new(None)),
            stdin_writer: Arc::new(Mutex::new(None)),
            is_remote: false,
        }),
    );
    assert!(runtime.active_session_summary().is_none());
    assert!(runtime.sessions.lock().unwrap().contains_key("acp_err"));
}

#[test]
fn notes_mcp_isolation_strictly_gates_vault_server_including_polish_paths() {
    let cli = Path::new("/usr/local/bin/brulion-cli");
    let polish_vault = "/home/janusz/notatki-żółć";

    // Strict isolation: notes_access=false must never attach the vault MCP server.
    assert!(build_local_mcp_servers(Some(cli), Some(polish_vault), false).is_empty());
    assert!(build_local_mcp_servers(Some(cli), Some("/vault"), false).is_empty());

    // notes_access=true attaches brulion-cli mcp --vault <root> preserving Unicode paths.
    let attached = build_local_mcp_servers(Some(cli), Some(polish_vault), true);
    assert_eq!(attached.len(), 1);
    assert_eq!(attached[0].name, "brulion");
    assert_eq!(attached[0].command, "/usr/local/bin/brulion-cli");
    assert_eq!(attached[0].args, vec!["mcp", "--vault", polish_vault]);
    assert!(attached[0].env.is_empty());

    // Missing CLI or empty/blank vault returns empty even when notes_access=true.
    assert!(build_local_mcp_servers(None, Some(polish_vault), true).is_empty());
    assert!(build_local_mcp_servers(Some(cli), None, true).is_empty());
    assert!(build_local_mcp_servers(Some(cli), Some("   "), true).is_empty());
}

#[test]
fn custom_agents_manage_crud_persistence_validation_and_polish_names() {
    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("shell-state.json");
    let bin_dir = dir.path().join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let exec_path = bin_dir.join("my-custom-acp");
    fs::write(&exec_path, "#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    fs::set_permissions(&exec_path, fs::Permissions::from_mode(0o755)).unwrap();

    let runtime = AcpAgentsRuntime::with_paths(Some(state_path.clone()), None, None);

    // Initial list contains built-ins and no custom agents.
    let initial = runtime
        .manage_custom_agents_in_dirs(
            std::slice::from_ref(&bin_dir),
            "list",
            None,
            None,
            None,
            None,
        )
        .expect("list");
    assert!(initial.custom_agents.is_empty());
    assert!(initial.agents.iter().any(|a| a.id == "antigravity"));
    assert!(initial.agents.iter().any(|a| a.id == "claude"));

    // Reject invalid IDs, built-in overwrites, empty/malformed commands, and NUL bytes.
    assert!(
        runtime
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "add",
                Some("".to_owned()),
                Some("Empty".to_owned()),
                Some("my-custom-acp".to_owned()),
                None,
            )
            .is_err()
    );
    assert!(
        runtime
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "add",
                Some("Bad ID!".to_owned()),
                Some("Bad".to_owned()),
                Some("my-custom-acp".to_owned()),
                None,
            )
            .is_err()
    );
    for builtin in ["antigravity", "claude", "codex", "gemini", "opencode"] {
        assert!(
            runtime
                .manage_custom_agents_in_dirs(
                    std::slice::from_ref(&bin_dir),
                    "add",
                    Some(builtin.to_owned()),
                    Some("Override".to_owned()),
                    Some("my-custom-acp".to_owned()),
                    None,
                )
                .is_err()
        );
    }
    assert!(
        runtime
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "add",
                Some("unclosed".to_owned()),
                None,
                Some("my-custom-acp 'unclosed".to_owned()),
                None,
            )
            .is_err()
    );
    assert!(
        runtime
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "add",
                Some("nul-cmd".to_owned()),
                None,
                Some("my-custom-acp\0--acp".to_owned()),
                None,
            )
            .is_err()
    );
    assert!(
        runtime
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "add",
                Some("nul-arg".to_owned()),
                None,
                Some("my-custom-acp".to_owned()),
                Some(vec!["--flag\0bad".to_owned()]),
            )
            .is_err()
    );
    assert!(
        runtime
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "add",
                Some("empty-cmd".to_owned()),
                None,
                Some("   ".to_owned()),
                None,
            )
            .is_err()
    );

    // Add valid custom agent with Polish display name.
    let added = runtime
        .manage_custom_agents_in_dirs(
            std::slice::from_ref(&bin_dir),
            "add",
            Some("moj-agent".to_owned()),
            Some("Mój agent żółć".to_owned()),
            Some("my-custom-acp --stdio".to_owned()),
            Some(vec!["--mode".to_owned(), "acp".to_owned()]),
        )
        .expect("add custom agent");
    assert_eq!(added.custom_agents.len(), 1);
    assert_eq!(added.custom_agents[0].id, "moj-agent");
    assert_eq!(added.custom_agents[0].name, "Mój agent żółć");
    let discovered = added
        .agents
        .iter()
        .find(|a| a.id == "moj-agent")
        .expect("custom agent discovered");
    assert!(discovered.installed);
    assert_eq!(discovered.name, "Mój agent żółć");
    assert_eq!(discovered.args, vec!["--stdio", "--mode", "acp"]);

    // Reject duplicate custom agent ID.
    assert!(
        runtime
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "add",
                Some("moj-agent".to_owned()),
                Some("Dup".to_owned()),
                Some("my-custom-acp".to_owned()),
                None,
            )
            .is_err()
    );

    // Reload from disk and verify persistence.
    let reloaded = AcpAgentsRuntime::with_paths(Some(state_path.clone()), None, None);
    let listed = reloaded
        .manage_custom_agents_in_dirs(
            std::slice::from_ref(&bin_dir),
            "list",
            None,
            None,
            None,
            None,
        )
        .expect("reloaded list");
    assert_eq!(listed.custom_agents.len(), 1);
    assert_eq!(listed.custom_agents[0].name, "Mój agent żółć");

    // Reject removing built-in or unknown custom agents, and unsupported actions.
    assert!(
        reloaded
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "remove",
                Some("claude".to_owned()),
                None,
                None,
                None,
            )
            .is_err()
    );
    assert!(
        reloaded
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "remove",
                Some("missing".to_owned()),
                None,
                None,
                None,
            )
            .is_err()
    );
    assert!(
        reloaded
            .manage_custom_agents_in_dirs(
                std::slice::from_ref(&bin_dir),
                "explode",
                None,
                None,
                None,
                None,
            )
            .is_err()
    );

    // Remove persisted custom agent and verify it stays gone after reload.
    let removed = reloaded
        .manage_custom_agents_in_dirs(
            std::slice::from_ref(&bin_dir),
            "remove",
            Some("moj-agent".to_owned()),
            None,
            None,
            None,
        )
        .expect("remove custom agent");
    assert!(removed.custom_agents.is_empty());
    let reloaded2 = AcpAgentsRuntime::with_paths(Some(state_path), None, None);
    let listed2 = reloaded2
        .manage_custom_agents_in_dirs(
            std::slice::from_ref(&bin_dir),
            "list",
            None,
            None,
            None,
            None,
        )
        .expect("reloaded2 list");
    assert!(listed2.custom_agents.is_empty());
}
