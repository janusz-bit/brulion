//! Agents' threads (`.brulion/chats/*.json`) a sync changes on disk while the app has them in
//! memory: writing a thread again keeps what the other device added (its messages, its rename),
//! a thread is written back to the file it was read from, and another thread's file is never
//! overwritten.

use std::sync::Arc;

use brulion_app_shell::{
    AgentThread, AgentsListResult, AppShell, PlatformKind, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use serde_json::{Value, json};

const VAULT: &str = "/notatnik";
const CHATS: &str = "/notatnik/.brulion/chats";

fn make_clock() -> Arc<FixedClock> {
    // Monday, 2026-12-07 14:00:00
    let dt = jiff::civil::date(2026, 12, 7).at(14, 0, 0, 0);
    Arc::new(FixedClock::new(dt, 1_796_652_000_000))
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

fn list(shell: &mut AppShell) -> AgentsListResult {
    serde_json::from_value(rpc(shell, "agents.list", json!({}))).unwrap()
}

fn thread_json(
    id: &str,
    title: &str,
    updated_at_ms: i64,
    messages: &[(&str, &str, &str)],
) -> Value {
    json!({
        "id": id,
        "title": title,
        "project": "Notatki",
        "model": "Brulion AI",
        "mode": "notes",
        "state": "idle",
        "updatedAgo": "12:00",
        "changedFilesCount": 0,
        "updatedAtMs": updated_at_ms,
        "messages": messages
            .iter()
            .map(|(id, role, text)| json!({ "id": id, "role": role, "text": text, "timestamp": "12:00" }))
            .collect::<Vec<_>>(),
    })
}

fn write_thread(fs: &MemFs, file: &str, thread: &Value) {
    fs.mkdir_p(CHATS);
    assert!(fs.write_file(
        &format!("{CHATS}/{file}"),
        serde_json::to_vec_pretty(thread).unwrap().as_slice(),
        None,
    ));
}

fn read_thread(fs: &MemFs, file: &str) -> AgentThread {
    let bytes = fs
        .read(&format!("{CHATS}/{file}"), 8 * 1024 * 1024)
        .unwrap()
        .unwrap_or_else(|| panic!("{file} is on disk"));
    serde_json::from_slice(&bytes).unwrap()
}

fn chat_files(fs: &MemFs) -> Vec<String> {
    let mut files: Vec<String> = fs
        .read_dir(CHATS)
        .unwrap_or_default()
        .into_iter()
        .filter(|name| name.ends_with(".json"))
        .collect();
    files.sort();
    files
}

fn texts(thread: &AgentThread) -> Vec<&str> {
    thread.messages.iter().map(|m| m.text.as_str()).collect()
}

#[test]
fn writing_a_thread_again_keeps_the_newer_revision_a_sync_brought() {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    write_thread(
        &fs,
        "thread-telefon.json",
        &thread_json(
            "thread-telefon",
            "Wątek z telefonu",
            1_700_000_000_000,
            &[("m1", "user", "Cześć, żółwiu")],
        ),
    );
    let mut shell = open_shell(&fs);
    assert_eq!(list(&mut shell).threads.len(), 1);

    // A sync brings the other device's newer revision: it renamed the thread and added a reply.
    write_thread(
        &fs,
        "thread-telefon.json",
        &thread_json(
            "thread-telefon",
            "Wątek przemianowany — ąćęłńóśźż",
            1_700_000_100_000,
            &[
                ("m1", "user", "Cześć, żółwiu"),
                ("m2", "assistant", "Odpowiedź z telefonu: zażółć gęślą jaźń"),
            ],
        ),
    );

    // Before the host follows the sync, the user writes in the same thread here.
    rpc(
        &mut shell,
        "agents.send",
        json!({ "threadId": "thread-telefon", "message": "Dziękuję, ślimaku" }),
    );

    let on_disk = read_thread(&fs, "thread-telefon.json");
    let disk_texts = texts(&on_disk);
    assert_eq!(disk_texts.len(), 4, "{disk_texts:?}");
    assert_eq!(disk_texts[0], "Cześć, żółwiu");
    assert_eq!(disk_texts[1], "Odpowiedź z telefonu: zażółć gęślą jaźń");
    assert_eq!(disk_texts[2], "Dziękuję, ślimaku");
    assert_eq!(
        on_disk.title, "Wątek przemianowany — ąćęłńóśźż",
        "the other device's rename stays"
    );

    // What the app shows is what it wrote.
    let listed = list(&mut shell);
    assert_eq!(listed.threads.len(), 1);
    assert_eq!(listed.threads[0], on_disk);

    // And a reload finds the same.
    rpc(&mut shell, "vault.open", json!({ "path": VAULT }));
    assert_eq!(list(&mut shell).threads[0], on_disk);
}

#[test]
fn a_rename_here_and_a_message_there_both_survive() {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    write_thread(
        &fs,
        "thread-laptop.json",
        &thread_json(
            "thread-laptop",
            "Plan tygodnia",
            1_700_000_000_000,
            &[("m1", "user", "Zaplanuj tydzień")],
        ),
    );
    let mut shell = open_shell(&fs);
    write_thread(
        &fs,
        "thread-laptop.json",
        &thread_json(
            "thread-laptop",
            "Plan tygodnia",
            1_796_652_500_000, // newer than this device's clock
            &[
                ("m1", "user", "Zaplanuj tydzień"),
                ("m2", "assistant", "Poniedziałek: źródła, wtorek: ćwiczenia"),
            ],
        ),
    );
    rpc(
        &mut shell,
        "agents.rename",
        json!({ "threadId": "thread-laptop", "title": "Mój tydzień — ęą" }),
    );
    let on_disk = read_thread(&fs, "thread-laptop.json");
    assert_eq!(
        on_disk.title, "Mój tydzień — ęą",
        "the rename made here stays"
    );
    assert_eq!(
        texts(&on_disk),
        vec![
            "Zaplanuj tydzień",
            "Poniedziałek: źródła, wtorek: ćwiczenia"
        ],
        "the message the sync brought stays"
    );
    assert_eq!(list(&mut shell).threads[0], on_disk);
}

#[test]
fn a_thread_is_written_back_to_the_file_it_was_read_from() {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    // Another device names its thread files after ids with Polish letters.
    write_thread(
        &fs,
        "wątek-żółwia.json",
        &thread_json(
            "wątek-żółwia",
            "Żółw i ślimak",
            1_700_000_000_000,
            &[("m1", "user", "Gdzie jest żółw?")],
        ),
    );
    let mut shell = open_shell(&fs);
    rpc(
        &mut shell,
        "agents.send",
        json!({ "threadId": "wątek-żółwia", "message": "Pod liściem łopianu" }),
    );
    assert_eq!(chat_files(&fs), vec!["wątek-żółwia.json".to_string()]);
    let on_disk = read_thread(&fs, "wątek-żółwia.json");
    assert_eq!(on_disk.messages.len(), 3, "{:?}", texts(&on_disk));
    assert_eq!(on_disk.messages[1].text, "Pod liściem łopianu");

    // Deleting the thread removes its file: a reload does not bring it back.
    rpc(
        &mut shell,
        "agents.delete",
        json!({ "threadId": "wątek-żółwia" }),
    );
    assert!(chat_files(&fs).is_empty(), "{:?}", chat_files(&fs));
    rpc(&mut shell, "vault.open", json!({ "path": VAULT }));
    assert!(list(&mut shell).threads.is_empty());
}

#[test]
fn another_threads_file_at_the_same_name_is_never_overwritten() {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    // `wtek-1` is the file name `wątek-1` is written to, but it already holds another thread.
    write_thread(
        &fs,
        "wtek-1.json",
        &thread_json(
            "wtek-1",
            "Cudzy wątek",
            1_700_000_000_000,
            &[("m1", "user", "Nie nadpisuj mnie")],
        ),
    );
    let mut shell = open_shell(&fs);
    rpc(
        &mut shell,
        "agents.recordTurn",
        json!({
            "threadId": "wątek-1",
            "userMessage": "Nowy wątek z ogonkami: ąę",
            "assistantMessage": "Zapisano",
        }),
    );
    let other = read_thread(&fs, "wtek-1.json");
    assert_eq!(other.id, "wtek-1");
    assert_eq!(texts(&other), vec!["Nie nadpisuj mnie"]);

    rpc(&mut shell, "vault.open", json!({ "path": VAULT }));
    let mut ids: Vec<String> = list(&mut shell).threads.into_iter().map(|t| t.id).collect();
    ids.sort();
    assert_eq!(ids, vec!["wtek-1".to_string(), "wątek-1".to_string()]);
}

/// A message that was not sent goes back into its field: it is in the thread and its file no more,
/// and what another device wrote there meanwhile stays.
#[test]
fn a_message_withdrawn_leaves_the_thread_and_its_file() {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    let mut shell = open_shell(&fs);
    let record = |shell: &mut AppShell, mut params: Value| {
        params["threadId"] = json!("w1");
        let recorded = rpc(shell, "agents.recordTurn", params);
        serde_json::from_value::<AgentThread>(recorded["thread"].clone()).unwrap()
    };
    record(
        &mut shell,
        json!({ "userMessage": "raz", "assistantMessage": "Odpowiedź" }),
    );
    let sent = record(&mut shell, json!({ "userMessage": "nie dojdzie — żółć" }));
    let id = sent.messages[2].id.clone();
    let file = chat_files(&fs).remove(0);
    let mut synced: Value = serde_json::to_value(read_thread(&fs, &file)).unwrap();
    let mut added = synced["messages"][0].clone();
    (added["id"], added["text"]) = (json!("z-telefonu"), json!("z telefonu"));
    synced["messages"].as_array_mut().unwrap().push(added);
    write_thread(&fs, &file, &synced);

    let left = record(&mut shell, json!({ "withdrawMessageId": id }));
    assert_eq!(texts(&left), ["raz", "Odpowiedź", "z telefonu"]);
    assert_eq!(texts(&read_thread(&fs, &file)), texts(&left));
    // Only a message of the user's own is.
    let answer = left.messages[1].id.clone();
    let left = record(&mut shell, json!({ "withdrawMessageId": answer }));
    assert_eq!(left.messages.len(), 3);
}

#[test]
fn new_threads_and_messages_after_restart_never_collide() {
    use std::collections::HashSet;

    let fs = MemFs::new();
    fs.mkdir_p(VAULT);

    // Session 1 creates a thread and records messages (including Polish diacritics).
    let first_thread_id = {
        let mut shell = open_shell(&fs);
        let res = rpc(
            &mut shell,
            "agents.send",
            json!({ "message": "Pierwszy wątek: zażółć gęślą jaźń ąćęłńóśźż" }),
        );
        let thread: AgentThread = serde_json::from_value(res["thread"].clone()).unwrap();
        assert_eq!(thread.messages.len(), 2);
        thread.id
    };

    // Session 2 (fresh AppShell::new() with identical FixedClock!) creates a brand-new thread
    // AND appends messages to the existing thread — no ID may ever collide.
    let (second_thread_id, forked_thread_id) = {
        let mut shell = open_shell(&fs);
        let before = list(&mut shell).threads;
        assert_eq!(before.len(), 1);
        assert_eq!(before[0].id, first_thread_id);
        let initial_msg_ids: HashSet<String> =
            before[0].messages.iter().map(|m| m.id.clone()).collect();
        assert_eq!(initial_msg_ids.len(), 2);

        // Creating a new thread after restart must never collide with or merge into the first.
        let created = rpc(
            &mut shell,
            "agents.send",
            json!({ "message": "Drugi wątek po restarcie: Źdźbło i Łódź" }),
        );
        let second: AgentThread = serde_json::from_value(created["thread"].clone()).unwrap();
        assert_ne!(second.id, first_thread_id);
        assert_eq!(second.messages.len(), 2);

        // Appending a turn to the first thread after restart must produce distinct message IDs.
        let appended = rpc(
            &mut shell,
            "agents.recordTurn",
            json!({
                "threadId": first_thread_id,
                "userMessage": "Dopisek po restarcie: ąćęłńóśźż",
                "assistantMessage": "Odpowiedź po restarcie: ZAŻÓŁĆ GĘŚLĄ JAŹŃ",
            }),
        );
        let updated: AgentThread = serde_json::from_value(appended["thread"].clone()).unwrap();
        assert_eq!(updated.messages.len(), 4);
        let all_msg_ids: HashSet<String> = updated.messages.iter().map(|m| m.id.clone()).collect();
        assert_eq!(
            all_msg_ids.len(),
            4,
            "message IDs collided after restart: {:?}",
            updated.messages
        );

        // Forking after restart must also get a distinct thread ID.
        let forked_val = rpc(
            &mut shell,
            "agents.fork",
            json!({ "threadId": first_thread_id }),
        );
        let forked: AgentThread = serde_json::from_value(forked_val["thread"].clone()).unwrap();
        assert_ne!(forked.id, first_thread_id);
        assert_ne!(forked.id, second.id);
        (second.id, forked.id)
    };

    // Session 3 reloads from disk and sees all 3 distinct threads with intact messages.
    let mut shell = open_shell(&fs);
    let threads = list(&mut shell).threads;
    assert_eq!(threads.len(), 3);
    let ids: HashSet<String> = threads.iter().map(|t| t.id.clone()).collect();
    assert!(ids.contains(&first_thread_id));
    assert!(ids.contains(&second_thread_id));
    assert!(ids.contains(&forked_thread_id));
    let first = threads.iter().find(|t| t.id == first_thread_id).unwrap();
    assert_eq!(first.messages.len(), 4);
    assert_eq!(first.messages[2].text, "Dopisek po restarcie: ąćęłńóśźż");
    assert_eq!(
        first.messages[3].text,
        "Odpowiedź po restarcie: ZAŻÓŁĆ GĘŚLĄ JAŹŃ"
    );

    // An independent device with its own vault and identical FixedClock must also produce
    // completely disjoint thread and message IDs (CSPRNG entropy, never sequential `thread-1`).
    let fs_other = MemFs::new();
    fs_other.mkdir_p(VAULT);
    let mut other_shell = open_shell(&fs_other);
    let other_val = rpc(
        &mut other_shell,
        "agents.send",
        json!({ "message": "Wątek na drugim urządzeniu: żółć" }),
    );
    let other_thread: AgentThread = serde_json::from_value(other_val["thread"].clone()).unwrap();
    assert!(
        !ids.contains(&other_thread.id),
        "independent device generated colliding thread ID: {}",
        other_thread.id
    );
    let local_msg_ids: HashSet<String> = threads
        .iter()
        .flat_map(|t| t.messages.iter().map(|m| m.id.clone()))
        .collect();
    for m in &other_thread.messages {
        assert!(
            !local_msg_ids.contains(&m.id),
            "independent device generated colliding message ID: {}",
            m.id
        );
    }
}

#[test]
fn deleting_legacy_ai_markdown_thread_does_not_resurrect_on_reload() {
    let fs = MemFs::new();
    fs.mkdir_p(&format!("{VAULT}/AI"));
    let legacy_path = "AI/2026-12-01 Zażółć gęślą jaźń.md";
    let legacy_md = "---\ntasks: ignore\n---\n- 🧑 Cześć, żółwiu!\n- 🤖 Gotowe.\n";
    assert!(fs.write_file(
        &format!("{VAULT}/{legacy_path}"),
        legacy_md.as_bytes(),
        None
    ));

    let mut shell = open_shell(&fs);
    let threads = list(&mut shell).threads;
    assert_eq!(threads.len(), 1);
    let legacy_id = threads[0].id.clone();
    assert!(legacy_id.starts_with("ai-note-"), "{legacy_id}");

    // Even if the user interacted with it (creating a .brulion/chats/ai-note-*.json file too),
    // deleting it must remove BOTH the persisted JSON and trash the underlying AI/*.md file.
    rpc(
        &mut shell,
        "agents.rename",
        json!({ "threadId": legacy_id, "title": "Zmieniony tytuł" }),
    );
    let del = rpc(
        &mut shell,
        "agents.delete",
        json!({ "threadId": legacy_id }),
    );
    assert_eq!(del["deleted"], true);
    assert!(list(&mut shell).threads.is_empty());
    assert!(
        fs.metadata(&format!("{VAULT}/{legacy_path}")).is_none(),
        "legacy AI/*.md should be moved to .trash/"
    );

    // Reloading a brand-new AppShell must NOT resurrect the deleted legacy thread.
    let mut reloaded = open_shell(&fs);
    assert!(
        list(&mut reloaded).threads.is_empty(),
        "legacy AI/*.md thread resurrected after reload!"
    );
}
