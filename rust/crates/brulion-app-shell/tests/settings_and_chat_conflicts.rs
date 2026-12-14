//! Sync Center support (`sync.status`, `conflicts.list`, `conflicts.resolve`) for the conflict
//! copies of the notebook's settings (`.brulion/config.conflict-*.json`,
//! `.brulion/config.sync-conflict-*.json`) and of the agents' threads
//! (`.brulion/chats/<id>.conflict-*.json`), and the threads read deterministically when a copy
//! lies beside a thread's own file.

use std::io::Write;
use std::sync::Arc;

use brulion_app_shell::{
    AgentThread, AgentsListResult, AppShell, ConflictsListResult, ConflictsResolveResult,
    PlatformKind, ShellConfig, SyncStateKind, SyncStatus, TrashListResult, UiLanguage,
    VaultConfigDto,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const VAULT: &str = "/notatnik";
const CONFIG: &str = ".brulion/config.json";
const CONFIG_GITHUB_COPY: &str = ".brulion/config.conflict-GitHub-20261214-101010.json";
const CONFIG_SYNCTHING_COPY: &str = ".brulion/config.sync-conflict-20261214-101500-ABCDEFG.json";

fn write_mem(fs: &MemFs, rel: &str, bytes: &[u8]) {
    let path = format!("{VAULT}/{rel}");
    if let Some(parent) = path.rfind('/').filter(|&i| i > 0).map(|i| &path[..i]) {
        fs.create_dir_all(parent);
    }
    let mut w = fs.create_truncate(&path).expect("create_truncate");
    w.write_all(bytes).expect("write_all");
    w.sync().expect("sync");
}

fn read_mem(fs: &MemFs, rel: &str) -> Option<Vec<u8>> {
    fs.read(&format!("{VAULT}/{rel}"), 16 * 1024 * 1024)
        .ok()
        .flatten()
}

fn read_mem_text(fs: &MemFs, rel: &str) -> String {
    String::from_utf8(read_mem(fs, rel).unwrap_or_else(|| panic!("{rel} is on disk")))
        .expect("utf8")
}

fn open_shell(fs: &MemFs) -> AppShell {
    fs.create_dir_all(VAULT);
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 14).at(10, 30, 0, 0),
        1_797_244_200_000,
    ));
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            time_zone: TimeZone::UTC,
            vault_path: Some(VAULT.to_string()),
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc("vault.open", json!({ "path": VAULT }))
        .expect("vault.open");
    let _ = shell.drain_events();
    shell
}

fn rpc<T: serde::de::DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let value = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e}"));
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{method} decode failed: {e}"))
}

fn resolve(shell: &mut AppShell, id: &str, choice: &str) -> ConflictsResolveResult {
    rpc(
        shell,
        "conflicts.resolve",
        json!({ "conflictId": id, "choice": choice }),
    )
}

fn conflict_count(shell: &mut AppShell) -> usize {
    let status: SyncStatus = rpc(shell, "sync.status", json!({}));
    status.conflict_count
}

fn in_trash(shell: &mut AppShell, copy: &str) -> bool {
    let trash: TrashListResult = rpc(shell, "trash.list", json!({}));
    trash
        .items
        .iter()
        .any(|item| item.original_path == copy && item.trash_path.starts_with(".trash/"))
}

fn thread_json(id: &str, title: &str, updated_at_ms: i64, messages: &[(&str, &str)]) -> Vec<u8> {
    let thread = json!({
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
            .map(|(id, text)| json!({ "id": id, "role": "user", "text": text, "timestamp": "12:00" }))
            .collect::<Vec<_>>(),
    });
    serde_json::to_vec_pretty(&thread).expect("thread JSON")
}

fn threads(shell: &mut AppShell) -> Vec<AgentThread> {
    let list: AgentsListResult = rpc(shell, "agents.list", json!({}));
    list.threads
}

fn thread(shell: &mut AppShell, id: &str) -> AgentThread {
    let all = threads(shell);
    let mut found: Vec<AgentThread> = all.into_iter().filter(|t| t.id == id).collect();
    assert_eq!(found.len(), 1, "exactly one thread {id}");
    found.remove(0)
}

fn texts(thread: &AgentThread) -> Vec<&str> {
    thread.messages.iter().map(|m| m.text.as_str()).collect()
}

#[test]
fn settings_conflict_copies_are_listed_counted_and_resolved() {
    let fs = MemFs::new();
    let local = "{\n  \"journalsFolder\": \"Łódź\"\n}\n";
    let from_github = "{\n  \"journalsFolder\": \"Dziennik — zażółć gęślą jaźń\"\n}\n";
    let from_syncthing = "{\n  \"journalsFolder\": \"Dziennik — zażółć gęślą jaźń\",\n  \"attachmentsFolder\": \"Załączniki ąćęłńóśźż\"\n}\n";
    write_mem(&fs, "Żółw.md", "- zażółć gęślą jaźń\n".as_bytes());
    write_mem(&fs, CONFIG, local.as_bytes());
    write_mem(&fs, CONFIG_GITHUB_COPY, from_github.as_bytes());
    write_mem(&fs, CONFIG_SYNCTHING_COPY, from_syncthing.as_bytes());

    let mut shell = open_shell(&fs);
    let config: VaultConfigDto = rpc(&mut shell, "vault.getConfig", json!({}));
    assert_eq!(config.journals_folder, "Łódź");

    // Both copies are counted and listed, each with the settings it belongs to.
    let status: SyncStatus = rpc(&mut shell, "sync.status", json!({}));
    assert_eq!(status.state, SyncStateKind::Conflict);
    assert_eq!(status.conflict_count, 2);
    let listed: ConflictsListResult = rpc(&mut shell, "conflicts.list", json!({}));
    assert_eq!(listed.conflicts.len(), 2, "{:?}", listed.conflicts);
    for (copy, remote) in [
        (CONFIG_GITHUB_COPY, from_github),
        (CONFIG_SYNCTHING_COPY, from_syncthing),
    ] {
        let entry = listed
            .conflicts
            .iter()
            .find(|c| c.id == copy)
            .unwrap_or_else(|| panic!("{copy} listed"));
        assert_eq!(entry.path, CONFIG);
        assert_eq!(entry.local_content, local);
        assert_eq!(entry.remote_content, remote);
        assert!(entry.remote_preview.contains("zażółć gęślą jaźń"));
    }
    // A copy is never in the notebook's tree.
    let tree: Value = rpc(&mut shell, "tree.list", json!({}));
    assert!(!tree.to_string().contains("conflict"), "{tree}");

    // "Both" cannot hold two values of one key: refused, nothing changed.
    assert!(
        shell
            .handle_rpc(
                "conflicts.resolve",
                json!({ "conflictId": CONFIG_GITHUB_COPY, "choice": "both" }),
            )
            .is_err()
    );
    // Nor may a merged text that is no JSON object replace the settings.
    assert!(
        shell
            .handle_rpc(
                "conflicts.resolve",
                json!({
                    "conflictId": CONFIG_GITHUB_COPY,
                    "choice": "merged",
                    "mergedContent": "{ \"journalsFolder\": \"Łódź\"",
                }),
            )
            .is_err()
    );
    assert_eq!(read_mem_text(&fs, CONFIG), local);
    assert_eq!(read_mem_text(&fs, CONFIG_GITHUB_COPY), from_github);
    assert_eq!(conflict_count(&mut shell), 2);

    // "Remote": GitHub's settings replace this device's and are in use at once; the copy goes
    // to the trash.
    let first = resolve(&mut shell, CONFIG_GITHUB_COPY, "remote");
    assert!(first.resolved);
    assert_eq!(first.remaining, 1);
    assert_eq!(read_mem_text(&fs, CONFIG), from_github);
    assert!(read_mem(&fs, CONFIG_GITHUB_COPY).is_none());
    assert!(in_trash(&mut shell, CONFIG_GITHUB_COPY));
    let config: VaultConfigDto = rpc(&mut shell, "vault.getConfig", json!({}));
    assert_eq!(config.journals_folder, "Dziennik — zażółć gęślą jaźń");

    // "Both": the keys of the two versions, one JSON object.
    let second = resolve(&mut shell, CONFIG_SYNCTHING_COPY, "both");
    assert!(second.resolved);
    assert_eq!(second.remaining, 0);
    let merged: Value = serde_json::from_str(&read_mem_text(&fs, CONFIG)).expect("JSON settings");
    assert_eq!(merged["journalsFolder"], "Dziennik — zażółć gęślą jaźń");
    assert_eq!(merged["attachmentsFolder"], "Załączniki ąćęłńóśźż");
    assert!(read_mem(&fs, CONFIG_SYNCTHING_COPY).is_none());
    assert!(in_trash(&mut shell, CONFIG_SYNCTHING_COPY));
    let config: VaultConfigDto = rpc(&mut shell, "vault.getConfig", json!({}));
    assert_eq!(config.attachments_folder, "Załączniki ąćęłńóśźż");

    let status: SyncStatus = rpc(&mut shell, "sync.status", json!({}));
    assert_eq!(status.conflict_count, 0);
    assert_eq!(status.state, SyncStateKind::Local);
    let listed: ConflictsListResult = rpc(&mut shell, "conflicts.list", json!({}));
    assert!(listed.conflicts.is_empty());
}

#[test]
fn a_threads_own_file_wins_over_its_conflict_copy_and_the_copy_is_resolved() {
    let fs = MemFs::new();
    // "x.conflict-…" sorts before "x.json"; "zeszyt.json" before "zeszyt.sync-conflict-…": the
    // thread's own file wins either way.
    let x_copy = ".brulion/chats/x.conflict-telefon-20261214-101010.json";
    let x_local = thread_json(
        "x",
        "Wątek lokalny — ąćęłńóśźż",
        1_797_000_000_000,
        &[("m1", "Cześć, żółwiu"), ("m2", "Lokalna odpowiedź")],
    );
    let x_remote = thread_json(
        "x",
        "Wątek z telefonu — zażółć gęślą jaźń",
        1_797_000_100_000,
        &[
            ("m1", "Cześć, żółwiu"),
            ("m3", "Zdalna odpowiedź z telefonu"),
        ],
    );
    let z_copy = ".brulion/chats/zeszyt.sync-conflict-20261214-101010-ABCDEFG.json";
    let z_local = thread_json(
        "zeszyt",
        "Zeszyt — tutaj",
        1_797_000_000_000,
        &[("m1", "Łódź")],
    );
    let z_remote = thread_json(
        "zeszyt",
        "Zeszyt — Syncthing",
        1_797_000_200_000,
        &[("m1", "Łódź"), ("m2", "Gdańsk")],
    );
    write_mem(&fs, ".brulion/chats/x.json", &x_local);
    write_mem(&fs, x_copy, &x_remote);
    write_mem(&fs, ".brulion/chats/zeszyt.json", &z_local);
    write_mem(&fs, z_copy, &z_remote);

    let mut shell = open_shell(&fs);
    assert_eq!(threads(&mut shell).len(), 2);
    assert_eq!(thread(&mut shell, "x").title, "Wątek lokalny — ąćęłńóśźż");
    assert_eq!(
        texts(&thread(&mut shell, "x")),
        ["Cześć, żółwiu", "Lokalna odpowiedź"]
    );
    assert_eq!(thread(&mut shell, "zeszyt").title, "Zeszyt — tutaj");

    // The copies are counted and listed against the threads' own files.
    assert_eq!(conflict_count(&mut shell), 2);
    let listed: ConflictsListResult = rpc(&mut shell, "conflicts.list", json!({}));
    assert_eq!(listed.conflicts.len(), 2, "{:?}", listed.conflicts);
    let x_entry = listed
        .conflicts
        .iter()
        .find(|c| c.id == x_copy)
        .expect("x's copy listed");
    assert_eq!(x_entry.path, ".brulion/chats/x.json");
    assert!(x_entry.local_content.contains("Lokalna odpowiedź"));
    assert!(
        x_entry
            .remote_content
            .contains("Zdalna odpowiedź z telefonu")
    );
    let z_entry = listed
        .conflicts
        .iter()
        .find(|c| c.id == z_copy)
        .expect("zeszyt's copy listed");
    assert_eq!(z_entry.path, ".brulion/chats/zeszyt.json");

    // "Remote": the thread becomes the copy's — on disk and in the app, never combined again
    // with the version it replaced.
    let first = resolve(&mut shell, x_copy, "remote");
    assert!(first.resolved);
    assert_eq!(first.remaining, 1);
    assert_eq!(read_mem(&fs, ".brulion/chats/x.json"), Some(x_remote));
    assert!(read_mem(&fs, x_copy).is_none());
    assert!(in_trash(&mut shell, x_copy));
    let x = thread(&mut shell, "x");
    assert_eq!(x.title, "Wątek z telefonu — zażółć gęślą jaźń");
    assert_eq!(texts(&x), ["Cześć, żółwiu", "Zdalna odpowiedź z telefonu"]);

    // "Local": the thread stays as it is; the copy goes to the trash.
    let second = resolve(&mut shell, z_copy, "local");
    assert!(second.resolved);
    assert_eq!(second.remaining, 0);
    assert_eq!(read_mem(&fs, ".brulion/chats/zeszyt.json"), Some(z_local));
    assert!(read_mem(&fs, z_copy).is_none());
    assert!(in_trash(&mut shell, z_copy));
    let z = thread(&mut shell, "zeszyt");
    assert_eq!(z.title, "Zeszyt — tutaj");
    assert_eq!(texts(&z), ["Łódź"]);

    assert_eq!(threads(&mut shell).len(), 2);
    assert_eq!(conflict_count(&mut shell), 0);
}

#[test]
fn both_versions_of_a_thread_meet_and_a_copy_alone_is_never_lost() {
    let fs = MemFs::new();
    let y_copy = ".brulion/chats/y.conflict-telefon-20261214-101010.json";
    write_mem(
        &fs,
        ".brulion/chats/y.json",
        &thread_json(
            "y",
            "Zakupy",
            1_797_000_000_000,
            &[("m1", "Kup żółty ser"), ("m2", "Laptop: ćma")],
        ),
    );
    write_mem(
        &fs,
        y_copy,
        &thread_json(
            "y",
            "Zakupy",
            1_797_000_100_000,
            &[("m1", "Kup żółty ser"), ("m3", "Telefon: źdźbło")],
        ),
    );
    // A copy whose thread has no file of its own any more.
    let solo_copy = ".brulion/chats/solo.conflict-telefon-20261214-101010.json";
    let solo_bytes = thread_json(
        "solo",
        "Sam — ąćęłńóśźż",
        1_797_000_000_000,
        &[("m1", "Jedyna kopia")],
    );
    write_mem(&fs, solo_copy, &solo_bytes);

    let mut shell = open_shell(&fs);
    assert_eq!(threads(&mut shell).len(), 2);
    assert_eq!(texts(&thread(&mut shell, "solo")), ["Jedyna kopia"]);
    assert_eq!(conflict_count(&mut shell), 2);
    let listed: ConflictsListResult = rpc(&mut shell, "conflicts.list", json!({}));
    let solo_entry = listed
        .conflicts
        .iter()
        .find(|c| c.id == solo_copy)
        .expect("the lone copy listed");
    assert_eq!(solo_entry.path, ".brulion/chats/solo.json");

    // "Both": every message either version has, still one thread.
    let both = resolve(&mut shell, y_copy, "both");
    assert!(both.resolved);
    assert_eq!(both.remaining, 1);
    assert!(read_mem(&fs, y_copy).is_none());
    let on_disk: AgentThread =
        serde_json::from_slice(&read_mem(&fs, ".brulion/chats/y.json").expect("y.json"))
            .expect("y.json is a thread");
    let mut merged = texts(&on_disk);
    merged.sort_unstable();
    assert_eq!(merged, ["Kup żółty ser", "Laptop: ćma", "Telefon: źdźbło"]);
    let mut shown = texts(&thread(&mut shell, "y"))
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    shown.sort_unstable();
    assert_eq!(shown, ["Kup żółty ser", "Laptop: ćma", "Telefon: źdźbło"]);

    // The lone copy's thread goes on in its own file, never in the copy.
    let _ = shell
        .handle_rpc(
            "agents.send",
            json!({ "threadId": "solo", "message": "Dalej, żółwiu" }),
        )
        .expect("agents.send");
    let solo: AgentThread =
        serde_json::from_slice(&read_mem(&fs, ".brulion/chats/solo.json").expect("solo.json"))
            .expect("solo.json is a thread");
    assert_eq!(solo.id, "solo");
    assert!(texts(&solo).contains(&"Jedyna kopia"));
    assert!(texts(&solo).contains(&"Dalej, żółwiu"));
    assert_eq!(read_mem(&fs, solo_copy), Some(solo_bytes));
    assert_eq!(threads(&mut shell).len(), 2);
    assert_eq!(conflict_count(&mut shell), 1);
}
