//! Integration tests for ACP-first T3Code & Notes `AgentThread` protocol fields,
//! backward-compatible JSON deserialization, metadata-only `agents.recordTurn` updates,
//! fork/delegation metadata preservation, and sync merge persistence through `agent_threads.rs`.

use std::sync::Arc;

use brulion_app_shell::{
    AgentMode, AgentThread, AgentsListResult, AgentsSendResult, AppShell, PlatformKind,
    ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use serde_json::{Value, json};

const VAULT: &str = "/notatnik";
const CHATS: &str = "/notatnik/.brulion/chats";

fn make_clock() -> Arc<FixedClock> {
    let dt = jiff::civil::date(2026, 12, 19).at(10, 30, 0, 0);
    Arc::new(FixedClock::new(dt, 1_797_676_200_000))
}

fn open_shell(fs: &MemFs) -> AppShell {
    AppShell::new(
        Arc::new(fs.clone()),
        make_clock(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some(VAULT.to_string()),
            ..ShellConfig::default()
        },
    )
}

fn rpc(shell: &mut AppShell, method: &str, params: Value) -> Value {
    shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"))
}

fn list_threads(shell: &mut AppShell) -> Vec<AgentThread> {
    let res: AgentsListResult =
        serde_json::from_value(rpc(shell, "agents.list", json!({}))).unwrap();
    res.threads
}

fn read_chat_json(fs: &MemFs, filename: &str) -> Value {
    let bytes = fs
        .read(&format!("{CHATS}/{filename}"), 8 * 1024 * 1024)
        .unwrap()
        .unwrap_or_else(|| panic!("missing chat file {filename}"));
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn legacy_agent_thread_json_deserializes_without_new_acp_fields() {
    let legacy_json = json!({
        "id": "legacy-wątek-1",
        "title": "Stary wątek — ąćęłńóśźż",
        "project": "Notatki",
        "model": "Brulion AI",
        "mode": "notes",
        "state": "idle",
        "updatedAgo": "10:15",
        "changedFilesCount": 0,
        "updatedAtMs": 1_700_000_000_000_i64,
        "messages": [
            {
                "id": "m1",
                "role": "user",
                "text": "Zażółć gęślą jaźń",
                "timestamp": "10:15"
            }
        ]
    });

    let parsed: AgentThread = serde_json::from_value(legacy_json.clone()).unwrap();
    assert_eq!(parsed.id, "legacy-wątek-1");
    assert_eq!(parsed.title, "Stary wątek — ąćęłńóśźż");
    assert_eq!(parsed.notes_access, None);
    assert_eq!(parsed.acp_agent_id, None);
    assert_eq!(parsed.acp_session_id, None);
    assert_eq!(parsed.worktree_path, None);
    assert_eq!(parsed.env_mode, None);
    assert_eq!(parsed.target_device_id, None);

    // Optional None fields stay omitted from serialized JSON for backward compatibility.
    let serialized = serde_json::to_value(&parsed).unwrap();
    let obj = serialized.as_object().unwrap();
    for omitted in [
        "notesAccess",
        "acpAgentId",
        "acpSessionId",
        "worktreePath",
        "envMode",
        "targetDeviceId",
    ] {
        assert!(
            !obj.contains_key(omitted),
            "expected {omitted} to be omitted"
        );
    }

    // Loading a legacy chat file from disk through AppShell succeeds cleanly.
    let fs = MemFs::new();
    fs.mkdir_p(CHATS);
    assert!(fs.write_file(
        &format!("{CHATS}/legacy-wątek-1.json"),
        serde_json::to_vec_pretty(&legacy_json).unwrap().as_slice(),
        None,
    ));
    let mut shell = open_shell(&fs);
    let threads = list_threads(&mut shell);
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0], parsed);
}

#[test]
fn t3code_project_thread_with_notes_access_acp_worktree_and_delegation_persists_polish_diacritics()
{
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    let mut shell = open_shell(&fs);

    // Create a T3Code project thread in Build mode with Notes access explicitly enabled
    // plus ACP, worktree, branch, envMode, targetDeviceId, and delegation metadata.
    let created: AgentsSendResult = serde_json::from_value(rpc(
        &mut shell,
        "agents.recordTurn",
        json!({
            "threadId": "thread-delegacja-1",
            "title": "Refaktoryzacja źródeł — ąćęłńóśźż",
            "project": "brulion-żółw",
            "model": "claude-sonnet-4-6",
            "mode": "build",
            "notesAccess": true,
            "acpAgentId": "claude",
            "acpSessionId": "acp-sesja-łódź-01",
            "worktreePath": "/home/antigravity/worktrees/gałąź-ąćęłńóśźż",
            "branch": "feat/źródło-ąćęłńóśźż",
            "envMode": "worktree",
            "targetDeviceId": "komputer-kraków-01",
            "parentThreadId": "thread-rodzic-1",
            "forkFromMessageId": "msg-rodzic-7",
            "branchLabel": "Podzadanie: źródła ąę",
            "userMessage": "Sprawdź notatki i popraw kod w gałęzi ąćęłńóśźż",
            "assistantMessage": "Gotowe — zaktualizowano kod i sprawdzono notatki."
        }),
    ))
    .unwrap();

    let t = &created.thread;
    assert_eq!(t.id, "thread-delegacja-1");
    assert_eq!(t.title, "Refaktoryzacja źródeł — ąćęłńóśźż");
    assert_eq!(t.project, "brulion-żółw");
    assert_eq!(t.mode, AgentMode::Build);
    assert_eq!(t.notes_access, Some(true));
    assert_eq!(t.acp_agent_id.as_deref(), Some("claude"));
    assert_eq!(t.acp_session_id.as_deref(), Some("acp-sesja-łódź-01"));
    assert_eq!(
        t.worktree_path.as_deref(),
        Some("/home/antigravity/worktrees/gałąź-ąćęłńóśźż")
    );
    assert_eq!(t.branch.as_deref(), Some("feat/źródło-ąćęłńóśźż"));
    assert_eq!(t.env_mode.as_deref(), Some("worktree"));
    assert_eq!(t.target_device_id.as_deref(), Some("komputer-kraków-01"));
    assert_eq!(t.parent_thread_id.as_deref(), Some("thread-rodzic-1"));
    assert_eq!(t.fork_from_message_id.as_deref(), Some("msg-rodzic-7"));
    assert_eq!(t.branch_label.as_deref(), Some("Podzadanie: źródła ąę"));
    assert_eq!(t.messages.len(), 2);

    // Forking the thread preserves all new ACP/worktree/notesAccess fields.
    let forked: AgentsSendResult = serde_json::from_value(rpc(
        &mut shell,
        "agents.fork",
        json!({
            "threadId": "thread-delegacja-1",
            "fromMessageId": t.messages[0].id,
            "title": "Alternatywna gałąź — ąćęłńóśźż"
        }),
    ))
    .unwrap();
    assert_eq!(
        forked.thread.parent_thread_id.as_deref(),
        Some("thread-delegacja-1")
    );
    assert_eq!(
        forked.thread.fork_from_message_id.as_deref(),
        Some(t.messages[0].id.as_str())
    );
    assert_eq!(forked.thread.notes_access, Some(true));
    assert_eq!(forked.thread.acp_agent_id.as_deref(), Some("claude"));
    assert_eq!(
        forked.thread.acp_session_id.as_deref(),
        Some("acp-sesja-łódź-01")
    );
    assert_eq!(
        forked.thread.worktree_path.as_deref(),
        Some("/home/antigravity/worktrees/gałąź-ąćęłńóśźż")
    );
    assert_eq!(
        forked.thread.branch.as_deref(),
        Some("feat/źródło-ąćęłńóśźż")
    );
    assert_eq!(forked.thread.env_mode.as_deref(), Some("worktree"));
    assert_eq!(
        forked.thread.target_device_id.as_deref(),
        Some("komputer-kraków-01")
    );

    // Reload the vault from scratch and confirm every field round-trips identically.
    rpc(&mut shell, "vault.open", json!({ "path": VAULT }));
    let reloaded = list_threads(&mut shell);
    let reloaded_main = reloaded
        .iter()
        .find(|item| item.id == "thread-delegacja-1")
        .expect("main thread reloaded");
    assert_eq!(reloaded_main, &created.thread);
    let reloaded_fork = reloaded
        .iter()
        .find(|item| item.id == forked.thread.id)
        .expect("forked thread reloaded");
    assert_eq!(reloaded_fork, &forked.thread);
}

#[test]
fn metadata_only_record_turn_toggles_notes_access_without_dummy_messages_and_survives_sync_merge() {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    let mut shell = open_shell(&fs);

    // Start a pure T3Code thread via agents.send with notesAccess: false.
    let initial: AgentsSendResult = serde_json::from_value(rpc(
        &mut shell,
        "agents.send",
        json!({
            "message": "Zainicjuj repozytorium żółw",
            "project": "brulion",
            "mode": "build",
            "model": "codex",
            "notesAccess": false,
            "acpAgentId": "codex",
            "acpSessionId": "sesja-1",
            "worktreePath": "/tmp/wt/brulion",
            "branch": "main",
            "envMode": "worktree",
            "targetDeviceId": "mac-biuro"
        }),
    ))
    .unwrap();
    let thread_id = initial.thread.id.clone();
    let initial_msg_count = initial.thread.messages.len();
    assert_eq!(initial_msg_count, 2);
    assert_eq!(initial.thread.notes_access, Some(false));
    assert_eq!(initial.thread.acp_agent_id.as_deref(), Some("codex"));
    assert_eq!(initial.thread.branch.as_deref(), Some("main"));

    // Toggle notesAccess false -> true with metadata-only agents.recordTurn (no messages!).
    let enabled: AgentsSendResult = serde_json::from_value(rpc(
        &mut shell,
        "agents.recordTurn",
        json!({
            "threadId": thread_id,
            "notesAccess": true,
            "acpSessionId": "sesja-2-ąę",
            "title": "Wątek z notatkami — ąćęłńóśźż"
        }),
    ))
    .unwrap();
    assert_eq!(enabled.thread.notes_access, Some(true));
    assert_eq!(enabled.thread.acp_session_id.as_deref(), Some("sesja-2-ąę"));
    assert_eq!(enabled.thread.title, "Wątek z notatkami — ąćęłńóśźż");
    assert_eq!(
        enabled.thread.messages.len(),
        initial_msg_count,
        "metadata-only recordTurn must not add dummy messages"
    );

    // Simulate another synced device adding a message on disk while leaving notesAccess: true.
    let chat_file = format!("{thread_id}.json");
    let mut synced_json = read_chat_json(&fs, &chat_file);
    synced_json["updatedAtMs"] = json!(1_797_676_900_000_i64);
    synced_json["messages"].as_array_mut().unwrap().push(json!({
        "id": "m-sync-1",
        "role": "assistant",
        "text": "Zsynchronizowana wiadomość z drugiego urządzenia",
        "timestamp": "10:45"
    }));
    assert!(fs.write_file(
        &format!("{CHATS}/{chat_file}"),
        serde_json::to_vec_pretty(&synced_json).unwrap().as_slice(),
        None,
    ));

    // Toggle notesAccess true -> false (with empty assistantMessage string too) without adding messages.
    // Three-way merge through agent_threads.rs must keep BOTH our notesAccess=false AND the synced message!
    let disabled: AgentsSendResult = serde_json::from_value(rpc(
        &mut shell,
        "agents.recordTurn",
        json!({
            "threadId": thread_id,
            "notesAccess": false,
            "assistantMessage": "",
            "envMode": "local",
            "worktreePath": ""
        }),
    ))
    .unwrap();
    assert_eq!(disabled.thread.notes_access, Some(false));
    assert_eq!(disabled.thread.env_mode.as_deref(), Some("local"));
    assert_eq!(
        disabled.thread.worktree_path, None,
        "empty string clears optional worktreePath"
    );
    assert_eq!(
        disabled.thread.messages.len(),
        initial_msg_count + 1,
        "only the synced message was merged; no dummy message was appended"
    );
    assert_eq!(
        disabled.thread.messages.last().unwrap().text,
        "Zsynchronizowana wiadomość z drugiego urządzenia"
    );

    // Reopen vault and confirm persisted JSON matches in-memory state.
    rpc(&mut shell, "vault.open", json!({ "path": VAULT }));
    let reloaded = list_threads(&mut shell);
    assert_eq!(reloaded.len(), 1);
    assert_eq!(reloaded[0], disabled.thread);
    assert_eq!(reloaded[0].notes_access, Some(false));
    assert_eq!(reloaded[0].acp_session_id.as_deref(), Some("sesja-2-ąę"));
    assert_eq!(reloaded[0].env_mode.as_deref(), Some("local"));
    assert_eq!(reloaded[0].worktree_path, None);
}
