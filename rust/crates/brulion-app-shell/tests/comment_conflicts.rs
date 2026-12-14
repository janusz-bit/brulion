//! Sync Center support (`sync.status`, `conflicts.list`, `conflicts.resolve`, `notifications.list`)
//! for conflict copies of shared notebook comments under `.brulion/comments/`.

use std::io::Write;
use std::sync::Arc;

use brulion_app_shell::{
    AppShell, CommentListResult, ConflictHunkKind, ConflictsListResult, ConflictsResolveResult,
    DestinationKind, ExternalChange, ExternalChangeKind, ExternalChangesApplied,
    NotificationsListResult, PlatformKind, ShellConfig, ShellEvent, SyncStateKind, SyncStatus,
    TrashListResult, UiLanguage, VaultChangeReason,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const VAULT: &str = "/vault";

fn write_mem(fs: &MemFs, path: &str, bytes: &[u8]) {
    if let Some(parent) = path.rfind('/').filter(|&i| i > 0).map(|i| &path[..i]) {
        fs.create_dir_all(parent);
    }
    let mut w = fs.create_truncate(path).expect("create_truncate");
    w.write_all(bytes).expect("write_all");
    w.sync().expect("sync");
}

fn read_mem_text(fs: &MemFs, path: &str) -> String {
    let bytes = fs
        .read(path, 16 * 1024 * 1024)
        .expect("read")
        .expect("file fits");
    String::from_utf8(bytes).expect("utf8")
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

#[test]
fn github_and_syncthing_comment_conflict_copies_list_count_and_resolve_local_and_remote() {
    let fs = MemFs::new();
    let note = "Projekty/Żółw.md";
    write_mem(
        &fs,
        &format!("{VAULT}/{note}"),
        "# Żółw\n\n- Pierwszy akapit: zażółć gęślą jaźń ^k3f9ab\n".as_bytes(),
    );

    let root_id = "20261214-101200-ania-k3f9";
    let root_rel = format!(".brulion/comments/{root_id}.md");
    let root_gh_copy = format!(".brulion/comments/{root_id}.conflict-GitHub-20261214-101500.md");

    let reply_id = "20261214-101500-jan-p2x1";
    let reply_rel = format!(".brulion/comments/{reply_id}.md");
    let reply_st_copy =
        format!(".brulion/comments/{reply_id}.sync-conflict-20261214-102000-ABCDEFG.md");

    let root_local = concat!(
        "---\n",
        "note: Projekty/Żółw.md\n",
        "block: k3f9ab\n",
        "author: Ania Żółwińska\n",
        "created: 2026-12-14T10:12:00\n",
        "quote: \"Pierwszy akapit: zażółć gęślą jaźń\"\n",
        "---\n",
        "Lokalna uwaga Ani: ąćęłńóśźż.\n",
    );
    let root_remote = concat!(
        "---\n",
        "note: Projekty/Żółw.md\n",
        "block: k3f9ab\n",
        "author: Ania Żółwińska\n",
        "created: 2026-12-14T10:12:00\n",
        "quote: \"Pierwszy akapit: zażółć gęślą jaźń\"\n",
        "---\n",
        "Zdalna uwaga z GitHub: ĄĆĘŁŃÓŚŹŻ.\n",
    );
    let reply_local = format!(
        concat!(
            "---\n",
            "note: Projekty/Żółw.md\n",
            "block: k3f9ab\n",
            "author: Jan Źdźbło\n",
            "created: 2026-12-14T10:15:00\n",
            "reply-to: {root_id}\n",
            "---\n",
            "Lokalna odpowiedź Jana: żółć.\n",
        ),
        root_id = root_id
    );
    let reply_remote = format!(
        concat!(
            "---\n",
            "note: Projekty/Żółw.md\n",
            "block: k3f9ab\n",
            "author: Jan Źdźbło\n",
            "created: 2026-12-14T10:15:00\n",
            "reply-to: {root_id}\n",
            "---\n",
            "Zdalna odpowiedź Syncthing: zażółć gęślą jaźń!\n",
        ),
        root_id = root_id
    );

    write_mem(&fs, &format!("{VAULT}/{root_rel}"), root_local.as_bytes());
    write_mem(
        &fs,
        &format!("{VAULT}/{root_gh_copy}"),
        root_remote.as_bytes(),
    );
    write_mem(&fs, &format!("{VAULT}/{reply_rel}"), reply_local.as_bytes());
    write_mem(
        &fs,
        &format!("{VAULT}/{reply_st_copy}"),
        reply_remote.as_bytes(),
    );

    let mut shell = open_shell(&fs);

    // CommentStore excludes conflict copies: exactly one thread (root + reply).
    let comments_before: CommentListResult =
        rpc(&mut shell, "comments.list", json!({ "pageId": note }));
    assert_eq!(comments_before.threads.len(), 1);
    assert_eq!(comments_before.threads[0].root.id, root_id);
    assert_eq!(comments_before.threads[0].replies.len(), 1);
    assert_eq!(comments_before.threads[0].replies[0].id, reply_id);

    // sync.status counts both comment conflict copies.
    let status_before: SyncStatus = rpc(&mut shell, "sync.status", json!({}));
    assert_eq!(status_before.state, SyncStateKind::Conflict);
    assert_eq!(status_before.conflict_count, 2);

    // conflicts.list surfaces both GitHub and Syncthing comment conflict copies.
    let listed: ConflictsListResult = rpc(&mut shell, "conflicts.list", json!({}));
    assert_eq!(listed.conflicts.len(), 2);

    let gh_entry = listed
        .conflicts
        .iter()
        .find(|c| c.id == root_gh_copy)
        .expect("GitHub comment conflict listed");
    assert_eq!(gh_entry.path, root_rel);
    assert!(
        gh_entry
            .local_preview
            .contains("Lokalna uwaga Ani: ąćęłńóśźż")
    );
    assert!(
        gh_entry
            .remote_preview
            .contains("Zdalna uwaga z GitHub: ĄĆĘŁŃÓŚŹŻ")
    );
    assert!(
        gh_entry
            .hunks
            .iter()
            .any(|h| h.kind == ConflictHunkKind::Conflict)
    );

    let st_entry = listed
        .conflicts
        .iter()
        .find(|c| c.id == reply_st_copy)
        .expect("Syncthing comment conflict listed");
    assert_eq!(st_entry.path, reply_rel);
    assert!(st_entry.local_preview.contains("Lokalna odpowiedź Jana"));
    assert!(
        st_entry
            .remote_preview
            .contains("Zdalna odpowiedź Syncthing: zażółć gęślą jaźń!")
    );

    // 1. Resolve GitHub conflict copy with "local": keep local, trash conflict copy.
    let _ = shell.drain_events();
    let res_local: ConflictsResolveResult = rpc(
        &mut shell,
        "conflicts.resolve",
        json!({ "conflictId": root_gh_copy, "choice": "local" }),
    );
    assert!(res_local.resolved);
    assert_eq!(res_local.remaining, 1);
    assert_eq!(
        read_mem_text(&fs, &format!("{VAULT}/{root_rel}")),
        root_local
    );
    assert!(fs.metadata(&format!("{VAULT}/{root_gh_copy}")).is_none());

    let events = shell.drain_events();
    assert!(events.iter().any(|e| matches!(
        e,
        ShellEvent::VaultChanged {
            reason: VaultChangeReason::Pages,
            ..
        }
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        ShellEvent::SyncStatus { status }
            if status.conflict_count == 1 && status.state == SyncStateKind::Conflict
    )));

    // Resolved GitHub conflict copy is in .trash/.
    let trash_after_first: TrashListResult = rpc(&mut shell, "trash.list", json!({}));
    assert!(
        trash_after_first.items.iter().any(
            |item| item.original_path == root_gh_copy && item.trash_path.starts_with(".trash/")
        ),
        "GitHub comment conflict copy must be moved to .trash/: {:?}",
        trash_after_first.items
    );

    // 2. Resolve Syncthing conflict copy with "remote": overwrite reply with remote, trash copy.
    let res_remote: ConflictsResolveResult = rpc(
        &mut shell,
        "conflicts.resolve",
        json!({ "conflictId": reply_st_copy, "choice": "remote" }),
    );
    assert!(res_remote.resolved);
    assert_eq!(res_remote.remaining, 0);
    assert!(fs.metadata(&format!("{VAULT}/{reply_st_copy}")).is_none());

    let trash_after_second: TrashListResult = rpc(&mut shell, "trash.list", json!({}));
    assert!(
        trash_after_second
            .items
            .iter()
            .any(|item| item.original_path == reply_st_copy
                && item.trash_path.starts_with(".trash/")),
        "Syncthing comment conflict copy must be moved to .trash/: {:?}",
        trash_after_second.items
    );

    // comments.list reflects the resolved remote reply immediately without reloading the vault.
    let comments_after: CommentListResult =
        rpc(&mut shell, "comments.list", json!({ "pageId": note }));
    assert_eq!(comments_after.threads.len(), 1);
    assert_eq!(
        comments_after.threads[0].root.body,
        "Lokalna uwaga Ani: ąćęłńóśźż."
    );
    assert_eq!(comments_after.threads[0].replies.len(), 1);
    assert_eq!(comments_after.threads[0].replies[0].id, reply_id);
    assert_eq!(
        comments_after.threads[0].replies[0].parent_id.as_deref(),
        Some(root_id)
    );
    assert_eq!(
        comments_after.threads[0].replies[0].body,
        "Zdalna odpowiedź Syncthing: zażółć gęślą jaźń!"
    );

    let status_after: SyncStatus = rpc(&mut shell, "sync.status", json!({}));
    assert_eq!(status_after.conflict_count, 0);
    assert_eq!(status_after.state, SyncStateKind::Local);

    let listed_after: ConflictsListResult = rpc(&mut shell, "conflicts.list", json!({}));
    assert!(listed_after.conflicts.is_empty());
}

#[test]
fn comment_conflict_resolve_both_merges_fields_and_body_without_corrupting_frontmatter() {
    let fs = MemFs::new();
    let note = "Notatki/Gęśl.md";
    write_mem(
        &fs,
        &format!("{VAULT}/{note}"),
        "# Gęśl\n\n- Akapit testowy ^blk123\n".as_bytes(),
    );

    // Case A: identical body, diverging frontmatter (local has quote, remote has resolved: true
    // and extra custom key `kolor: żółty`). Merging "both" must NOT duplicate the body or leak
    // YAML frontmatter into the body.
    let id_a = "20261214-090000-ania-aaaa";
    let rel_a = format!(".brulion/comments/{id_a}.md");
    let copy_a = format!(".brulion/comments/{id_a}.conflict-GitHub-20261214-090500.md");
    write_mem(
        &fs,
        &format!("{VAULT}/{rel_a}"),
        concat!(
            "---\n",
            "note: Notatki/Gęśl.md\n",
            "block: blk123\n",
            "author: Ania Ąćęłń\n",
            "created: 2026-12-14T09:00:00\n",
            "quote: \"Cytat z żółwiem\"\n",
            "---\n",
            "Czy ten rozdział zostaje? Zażółć gęślą jaźń.\n",
        )
        .as_bytes(),
    );
    write_mem(
        &fs,
        &format!("{VAULT}/{copy_a}"),
        concat!(
            "---\n",
            "note: Notatki/Gęśl.md\n",
            "block: blk123\n",
            "author: Ania Ąćęłń\n",
            "created: 2026-12-14T09:00:00\n",
            "resolved: true\n",
            "kolor: żółty\n",
            "---\n",
            "Czy ten rozdział zostaje? Zażółć gęślą jaźń.\n",
        )
        .as_bytes(),
    );

    // Case B: reply comment with different Polish bodies on local and Syncthing copy.
    let id_b = "20261214-091000-jan-bbbb";
    let rel_b = format!(".brulion/comments/{id_b}.md");
    let copy_b = format!(".brulion/comments/{id_b}.sync-conflict-20261214-091500-ZYX9876.md");
    write_mem(
        &fs,
        &format!("{VAULT}/{rel_b}"),
        format!(
            concat!(
                "---\n",
                "note: Notatki/Gęśl.md\n",
                "block: blk123\n",
                "author: Jan Óśźż\n",
                "created: 2026-12-14T09:10:00\n",
                "reply-to: {id_a}\n",
                "---\n",
                "Wersja z laptopa: ąćęłń.\n",
            ),
            id_a = id_a
        )
        .as_bytes(),
    );
    write_mem(
        &fs,
        &format!("{VAULT}/{copy_b}"),
        format!(
            concat!(
                "---\n",
                "note: Notatki/Gęśl.md\n",
                "block: blk123\n",
                "author: Jan Óśźż\n",
                "created: 2026-12-14T09:10:00\n",
                "reply-to: {id_a}\n",
                "---\n",
                "Wersja z telefonu: óśźż.\n",
            ),
            id_a = id_a
        )
        .as_bytes(),
    );

    let mut shell = open_shell(&fs);

    let res_a: ConflictsResolveResult = rpc(
        &mut shell,
        "conflicts.resolve",
        json!({ "conflictId": copy_a, "choice": "both" }),
    );
    assert!(res_a.resolved);
    assert_eq!(res_a.remaining, 1);

    let merged_a_raw = read_mem_text(&fs, &format!("{VAULT}/{rel_a}"));
    assert!(
        merged_a_raw.contains("resolved: true\n"),
        "resolved field merged: {merged_a_raw}"
    );
    assert!(
        merged_a_raw.contains("quote: \"Cytat z żółwiem\"\n"),
        "local extra key preserved: {merged_a_raw}"
    );
    assert!(
        merged_a_raw.contains("kolor: żółty\n"),
        "remote extra key preserved: {merged_a_raw}"
    );
    assert_eq!(
        merged_a_raw.matches("note: Notatki/Gęśl.md").count(),
        1,
        "frontmatter must not be duplicated: {merged_a_raw}"
    );

    let res_b: ConflictsResolveResult = rpc(
        &mut shell,
        "conflicts.resolve",
        json!({ "conflictId": copy_b, "choice": "both" }),
    );
    assert!(res_b.resolved);
    assert_eq!(res_b.remaining, 0);

    let merged_b_raw = read_mem_text(&fs, &format!("{VAULT}/{rel_b}"));
    assert_eq!(
        merged_b_raw.matches("note: Notatki/Gęśl.md").count(),
        1,
        "reply frontmatter must not be duplicated: {merged_b_raw}"
    );
    assert!(
        merged_b_raw.contains(&format!("reply-to: {id_a}\n")),
        "reply-to preserved: {merged_b_raw}"
    );

    // CommentStore reads the merged thread cleanly immediately without reload.
    let comments: CommentListResult = rpc(&mut shell, "comments.list", json!({ "pageId": note }));
    assert_eq!(comments.threads.len(), 1);
    assert!(comments.threads[0].resolved);
    assert_eq!(comments.open_count, 0);
    assert_eq!(
        comments.threads[0].root.quote.as_deref(),
        Some("Cytat z żółwiem")
    );
    assert_eq!(
        comments.threads[0].root.body,
        "Czy ten rozdział zostaje? Zażółć gęślą jaźń."
    );
    assert_eq!(comments.threads[0].replies.len(), 1);
    let reply = &comments.threads[0].replies[0];
    assert_eq!(reply.parent_id.as_deref(), Some(id_a));
    assert_eq!(reply.block_id.as_deref(), Some("blk123"));
    assert!(reply.body.contains("Wersja z laptopa: ąćęłń."));
    assert!(reply.body.contains("Wersja z telefonu: óśźż."));
    assert!(
        !reply.body.contains("reply-to:"),
        "frontmatter must never leak into reply body: {}",
        reply.body
    );

    // Both conflict copies moved to .trash/.
    let trash: TrashListResult = rpc(&mut shell, "trash.list", json!({}));
    assert!(trash.items.iter().any(|i| i.original_path == copy_a));
    assert!(trash.items.iter().any(|i| i.original_path == copy_b));
}

#[test]
fn comment_conflict_three_way_merge_with_history_base_combines_disjoint_field_and_body_edits() {
    let fs = MemFs::new();
    let note = "Sprawy/Łąka.md";
    write_mem(
        &fs,
        &format!("{VAULT}/{note}"),
        "# Łąka\n\n- Wiersz\n".as_bytes(),
    );

    let mut shell = open_shell(&fs);

    // Create initial comment via RPC (base state: unresolved, body "Pierwotna treść: żółw.").
    let added: CommentListResult = rpc(
        &mut shell,
        "comments.add",
        json!({
            "pageId": note,
            "author": "Ania Żółwińska",
            "body": "Pierwotna treść: żółw.",
            "quote": "Wiersz"
        }),
    );
    let id = added.threads[0].root.id.clone();
    let comment_rel = format!(".brulion/comments/{id}.md");

    // Local device marks thread resolved (snapshots the base version into Vault History!).
    let resolved_local: CommentListResult = rpc(
        &mut shell,
        "comments.resolve",
        json!({ "pageId": note, "commentId": id, "resolved": true }),
    );
    assert!(resolved_local.threads[0].resolved);

    // Remote device edited the body (starting from the unresolved base) and produced a conflict copy.
    let copy_rel = format!(".brulion/comments/{id}.conflict-GitHub-20261214-103500.md");
    let remote_text = concat!(
        "---\n",
        "note: Sprawy/Łąka.md\n",
        "author: Ania Żółwińska\n",
        "created: 2026-12-14T10:30:00\n",
        "quote: \"Wiersz\"\n",
        "---\n",
        "Poprawiona treść z GitHub: ąćęłńóśźż.\n",
    );
    write_mem(&fs, &format!("{VAULT}/{copy_rel}"), remote_text.as_bytes());

    // Discovered without reloading the vault!
    let status: SyncStatus = rpc(&mut shell, "sync.status", json!({}));
    assert_eq!(status.conflict_count, 1);
    assert_eq!(status.state, SyncStateKind::Conflict);

    // Resolve with "both": 3-way merge keeps local `resolved: true` AND takes remote's body edit
    // cleanly without duplicating the unchanged base body!
    let res: ConflictsResolveResult = rpc(
        &mut shell,
        "conflicts.resolve",
        json!({ "conflictId": copy_rel, "choice": "both" }),
    );
    assert!(res.resolved);
    assert_eq!(res.remaining, 0);
    assert!(fs.metadata(&format!("{VAULT}/{copy_rel}")).is_none());

    let comments: CommentListResult = rpc(&mut shell, "comments.list", json!({ "pageId": note }));
    assert_eq!(comments.threads.len(), 1);
    assert!(
        comments.threads[0].resolved,
        "local resolved=true must be kept"
    );
    assert_eq!(
        comments.threads[0].root.body,
        "Poprawiona treść z GitHub: ąćęłńóśźż."
    );
    assert_eq!(comments.threads[0].root.quote.as_deref(), Some("Wiersz"));

    // Original file on disk has clean single frontmatter.
    let disk = read_mem_text(&fs, &format!("{VAULT}/{comment_rel}"));
    assert_eq!(disk.matches("note: Sprawy/Łąka.md").count(), 1);
}

#[test]
fn comment_conflict_resolve_merged_missing_original_and_external_changes() {
    let fs = MemFs::new();
    let note = "Źdźbło.md";
    write_mem(&fs, &format!("{VAULT}/{note}"), "# Źdźbło\n".as_bytes());

    let mut shell = open_shell(&fs);

    // 1. Add a comment, then drop a conflict copy externally and resolve via choice: "merged".
    let added: CommentListResult = rpc(
        &mut shell,
        "comments.add",
        json!({
            "pageId": note,
            "author": "Marek Ćma",
            "body": "Lokalny komentarz: ąćęłń."
        }),
    );
    let id = added.threads[0].root.id.clone();
    let copy_rel = format!(".brulion/comments/{id}.conflict-GitHub-20261214-104000.md");
    write_mem(
        &fs,
        &format!("{VAULT}/{copy_rel}"),
        concat!(
            "---\n",
            "note: Źdźbło.md\n",
            "author: Marek Ćma\n",
            "created: 2026-12-14T10:30:00\n",
            "---\n",
            "Zdalny komentarz: óśźż.\n",
        )
        .as_bytes(),
    );

    // Incremental external watcher notification stays incremental and updates conflict views.
    let applied = shell
        .apply_external_changes(&[ExternalChange::new(
            ExternalChangeKind::Created,
            copy_rel.as_str(),
        )])
        .expect("apply_external_changes");
    assert_eq!(applied, ExternalChangesApplied::Incremental);

    let notifs: NotificationsListResult = rpc(&mut shell, "notifications.list", json!({}));
    let conflict_notif = notifs
        .items
        .iter()
        .find(|n| n.body.contains(&copy_rel))
        .expect("comment conflict appears in notifications");
    assert_eq!(
        conflict_notif.target.as_ref().map(|t| t.destination),
        Some(DestinationKind::Settings),
        "comment conflict notification must target Settings instead of an unopenable .brulion page"
    );

    let merged_content = concat!(
        "---\n",
        "note: Źdźbło.md\n",
        "author: Marek Ćma\n",
        "created: 2026-12-14T10:30:00\n",
        "resolved: true\n",
        "---\n",
        "Scalony komentarz: ąćęłńóśźż.\n",
    );
    let res: ConflictsResolveResult = rpc(
        &mut shell,
        "conflicts.resolve",
        json!({
            "conflictId": copy_rel,
            "choice": "merged",
            "mergedContent": merged_content,
        }),
    );
    assert!(res.resolved);
    assert_eq!(res.remaining, 0);

    let comments: CommentListResult = rpc(&mut shell, "comments.list", json!({ "pageId": note }));
    assert_eq!(comments.threads.len(), 1);
    assert!(comments.threads[0].resolved);
    assert_eq!(
        comments.threads[0].root.body,
        "Scalony komentarz: ąćęłńóśźż."
    );

    // 2. Orphan conflict copy whose local original was deleted: choice "both" restores it cleanly.
    let orphan_id = "20261214-104500-ola-cccc";
    let orphan_copy =
        format!(".brulion/comments/{orphan_id}.sync-conflict-20261214-105000-1234ABC.md");
    write_mem(
        &fs,
        &format!("{VAULT}/{orphan_copy}"),
        concat!(
            "---\n",
            "note: Źdźbło.md\n",
            "author: Ola Łąka\n",
            "created: 2026-12-14T10:45:00\n",
            "---\n",
            "Przywrócony komentarz z kopii konfliktu: zażółć.\n",
        )
        .as_bytes(),
    );

    let listed: ConflictsListResult = rpc(&mut shell, "conflicts.list", json!({}));
    assert_eq!(listed.conflicts.len(), 1);
    assert_eq!(listed.conflicts[0].id, orphan_copy);
    assert_eq!(
        listed.conflicts[0].path,
        format!(".brulion/comments/{orphan_id}.md")
    );

    let res_orphan: ConflictsResolveResult = rpc(
        &mut shell,
        "conflicts.resolve",
        json!({ "conflictId": orphan_copy, "choice": "both" }),
    );
    assert!(res_orphan.resolved);
    assert_eq!(res_orphan.remaining, 0);

    let comments_after: CommentListResult =
        rpc(&mut shell, "comments.list", json!({ "pageId": note }));
    assert_eq!(comments_after.threads.len(), 2);
    assert!(comments_after.threads.iter().any(|t| t.root.id == orphan_id
        && t.root.body == "Przywrócony komentarz z kopii konfliktu: zażółć."));

    let trash: TrashListResult = rpc(&mut shell, "trash.list", json!({}));
    assert!(trash.items.iter().any(|i| i.original_path == copy_rel));
    assert!(trash.items.iter().any(|i| i.original_path == orphan_copy));

    // 3. External deletion of a conflict copy resets sync.status back to Local / 0.
    let transient_copy =
        ".brulion/comments/20261214-105500-ola-dddd.conflict-GitHub-20261214-105600.md";
    write_mem(
        &fs,
        &format!("{VAULT}/{transient_copy}"),
        "---\nnote: Źdźbło.md\nauthor: Ola\n---\nChwilowa kopia\n".as_bytes(),
    );
    let status_with: SyncStatus = rpc(&mut shell, "sync.status", json!({}));
    assert_eq!(status_with.conflict_count, 1);
    assert_eq!(status_with.state, SyncStateKind::Conflict);

    assert!(fs.remove_file(&format!("{VAULT}/{transient_copy}")));
    let status_without: SyncStatus = rpc(&mut shell, "sync.status", json!({}));
    assert_eq!(status_without.conflict_count, 0);
    assert_eq!(status_without.state, SyncStateKind::Local);
}

#[test]
fn mixed_note_and_comment_conflicts_with_polish_device_suffix_and_escaped_quote() {
    let fs = MemFs::new();
    let note = "Notatka.md";
    write_mem(&fs, &format!("{VAULT}/{note}"), b"- Lokalna notatka\n");
    write_mem(
        &fs,
        &format!("{VAULT}/Notatka.conflict-GitHub-20261214-101000.md"),
        b"- Zdalna notatka\n",
    );

    let id = "20261214-101200-ania-zzzz";
    let comment_rel = format!(".brulion/comments/{id}.md");
    let copy_rel = format!(".brulion/comments/{id}.conflict-Mój-laptop-20261214-101500 2.md");
    let quote_raw = r#"Powiedział "tak" i c:\dom\żółw\"#;
    write_mem(
        &fs,
        &format!("{VAULT}/{comment_rel}"),
        concat!(
            "---\n",
            "note: Notatka.md\n",
            "author: Ania Żółwińska\n",
            "created: 2026-12-14T10:12:00\n",
            "quote: \"Powiedział \\\"tak\\\" i c:\\\\dom\\\\żółw\\\\\"\n",
            "---\n",
            "Lokalna uwaga: ąćęłń.\n",
        )
        .as_bytes(),
    );
    write_mem(
        &fs,
        &format!("{VAULT}/{copy_rel}"),
        concat!(
            "---\n",
            "note: Notatka.md\n",
            "author: Ania Żółwińska\n",
            "created: 2026-12-14T10:12:00\n",
            "resolved: true\n",
            "---\n",
            "Lokalna uwaga: ąćęłń.\n",
        )
        .as_bytes(),
    );

    let mut shell = open_shell(&fs);

    let status: SyncStatus = rpc(&mut shell, "sync.status", json!({}));
    assert_eq!(status.state, SyncStateKind::Conflict);
    assert_eq!(status.conflict_count, 2);

    let listed: ConflictsListResult = rpc(&mut shell, "conflicts.list", json!({}));
    assert_eq!(listed.conflicts.len(), 2);
    assert!(
        listed
            .conflicts
            .iter()
            .any(|c| c.id == copy_rel && c.path == comment_rel)
    );
    assert!(listed.conflicts.iter().any(|c| c.path == note));

    // Resolve the comment conflict with "both": keeps escaped quote losslessly and sets resolved.
    let res_comment: ConflictsResolveResult = rpc(
        &mut shell,
        "conflicts.resolve",
        json!({ "conflictId": copy_rel, "choice": "both" }),
    );
    assert!(res_comment.resolved);
    assert_eq!(res_comment.remaining, 1);

    let comments: CommentListResult = rpc(&mut shell, "comments.list", json!({ "pageId": note }));
    assert_eq!(comments.threads.len(), 1);
    assert!(comments.threads[0].resolved);
    assert_eq!(comments.threads[0].root.quote.as_deref(), Some(quote_raw));
    assert_eq!(comments.threads[0].root.body, "Lokalna uwaga: ąćęłń.");

    // Resolve the remaining note conflict as well.
    let res_note: ConflictsResolveResult = rpc(
        &mut shell,
        "conflicts.resolve",
        json!({ "conflictId": "Notatka.conflict-GitHub-20261214-101000.md", "choice": "local" }),
    );
    assert!(res_note.resolved);
    assert_eq!(res_note.remaining, 0);

    let trash: TrashListResult = rpc(&mut shell, "trash.list", json!({}));
    assert!(trash.items.iter().any(|i| i.original_path == copy_rel));
    assert!(
        trash
            .items
            .iter()
            .any(|i| i.original_path == "Notatka.conflict-GitHub-20261214-101000.md")
    );
}
