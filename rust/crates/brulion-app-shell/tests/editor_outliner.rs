//! End-to-end outliner & document editor tests verifying every `EditorCommand` variant
//! (`appendBlock`, `insertBlockAfter`, `updateBlock`, `splitBlock`, `mergeWithPrevious`,
//! `indentBlock`, `outdentBlock`, `moveBlock`, `deleteBlock`, `toggleBlockTask`,
//! `toggleBlockFold`, `undo`, `redo`, `setMode`, `replaceSource`), Markdown round-trip
//! persistence in `Vault`, and live incremental `VaultIndex` synchronization (backlinks, tags,
//! tasks, and search).

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, EditorStateResult, NoteMode, PageBacklinksResult, PlatformKind, SearchQueryResult,
    ShellConfig, TagsListResult, TasksListResult, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::json;

fn make_shell() -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Plan.md",
        b"- Pierwszy punkt\n- Drugi punkt\n- Trzeci punkt\n",
        None,
    );
    fs.write_file("/vault/Cel.md", b"- Docelowa notatka\n", None);

    let dt = jiff::civil::date(2026, 12, 7).at(10, 30, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_796_639_400_000));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    (shell, fs)
}

fn run_editor_cmd(
    shell: &mut AppShell,
    page_id: &str,
    command: serde_json::Value,
) -> EditorStateResult {
    let val = shell
        .handle_rpc(
            "editor.command",
            json!({ "pageId": page_id, "command": command }),
        )
        .unwrap();
    serde_json::from_value(val).unwrap()
}

#[test]
fn outliner_editing_commands_persist_markdown_and_support_undo_redo() {
    let (mut shell, fs) = make_shell();

    let open: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc("editor.open", json!({ "pageId": "Plan.md" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(open.mode, NoteMode::Outline);
    assert_eq!(open.blocks.len(), 3);
    assert_eq!(open.blocks[0].text, "Pierwszy punkt");
    assert_eq!(open.blocks[1].text, "Drugi punkt");
    assert_eq!(open.blocks[2].text, "Trzeci punkt");

    let first_id = open.blocks[0].id.clone();
    let second_id = open.blocks[1].id.clone();

    // 1. appendBlock (task)
    let st = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "appendBlock", "text": "Zadanie końcowe #praca", "isTask": true }),
    );
    assert_eq!(st.blocks.len(), 4);
    assert_eq!(st.blocks[3].is_task, Some(true));
    assert_eq!(st.blocks[3].done, Some(false));
    assert_eq!(st.blocks[3].text, "Zadanie końcowe #praca");
    let task_block_id = st.blocks[3].id.clone();

    // Verify markdown written to Vault (MemFs).
    let raw = String::from_utf8(fs.file("/vault/Plan.md").unwrap()).unwrap();
    assert!(raw.contains("- [ ] Zadanie końcowe #praca"));

    // 2. insertBlockAfter (child indented under first block)
    let st = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({
            "type": "insertBlockAfter",
            "afterBlockId": first_id,
            "text": "Podpunkt żółty",
            "indent": 1
        }),
    );
    assert_eq!(st.blocks.len(), 5);
    assert_eq!(st.blocks[1].text, "Podpunkt żółty");
    assert_eq!(st.blocks[1].indent, 1);
    assert_eq!(st.blocks[0].has_children, Some(true));
    let child_id = st.blocks[1].id.clone();

    // 3. toggleBlockFold on parent (device-local: does not alter markdown!)
    let source_before_fold = st.source.clone();
    let st = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "toggleBlockFold", "blockId": first_id }),
    );
    assert_eq!(st.blocks[0].collapsed, Some(true));
    assert_eq!(st.blocks[0].hidden_count, Some(1));
    assert_eq!(st.source, source_before_fold);

    // Unfold again.
    let st = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "toggleBlockFold", "blockId": first_id }),
    );
    assert_eq!(st.blocks[0].collapsed, Some(false));
    assert_eq!(st.blocks[0].hidden_count, None);

    // 4. outdentBlock and indentBlock round-trip on child
    let st = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "outdentBlock", "blockId": child_id }),
    );
    assert_eq!(st.blocks[1].indent, 0);

    let st = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "indentBlock", "blockId": child_id }),
    );
    assert_eq!(st.blocks[1].indent, 1);

    // 5. updateBlock on plain block and on task block (preserves checkbox!)
    let st = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "updateBlock", "blockId": second_id, "text": "Drugi punkt zmieniony" }),
    );
    assert!(st.blocks.iter().any(|b| b.text == "Drugi punkt zmieniony"));

    let st = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({
            "type": "updateBlock",
            "blockId": task_block_id,
            "text": "Zadanie z linkiem [[Cel]] #praca/pilne"
        }),
    );
    let updated_task = st.blocks.iter().find(|b| b.id == task_block_id).unwrap();
    assert_eq!(updated_task.is_task, Some(true));
    assert_eq!(updated_task.done, Some(false));
    assert_eq!(updated_task.text, "Zadanie z linkiem [[Cel]] #praca/pilne");

    // 6. toggleBlockTask flips todo -> done -> todo
    let st = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "toggleBlockTask", "blockId": task_block_id }),
    );
    assert_eq!(
        st.blocks
            .iter()
            .find(|b| b.id == task_block_id)
            .unwrap()
            .done,
        Some(true)
    );
    assert!(st.source.contains("✅ 2026-12-07"));

    let st = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "toggleBlockTask", "blockId": task_block_id }),
    );
    assert_eq!(
        st.blocks
            .iter()
            .find(|b| b.id == task_block_id)
            .unwrap()
            .done,
        Some(false)
    );
    assert!(!st.source.contains("✅ 2026-12-07"));

    // 7. splitBlock and mergeWithPrevious (Polish multi-byte UTF-8 text)
    let split_offset = "Drugi ".len();
    let st = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "splitBlock", "blockId": second_id, "offset": split_offset }),
    );
    assert_eq!(st.blocks.len(), 6);
    let idx_second = st.blocks.iter().position(|b| b.id == second_id).unwrap();
    assert_eq!(st.blocks[idx_second].text, "Drugi ");
    assert_eq!(st.blocks[idx_second + 1].text, "punkt zmieniony");
    let split_right_id = st.blocks[idx_second + 1].id.clone();

    let st = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "mergeWithPrevious", "blockId": split_right_id }),
    );
    assert_eq!(st.blocks.len(), 5);
    let merged = st.blocks.iter().find(|b| b.id == second_id).unwrap();
    assert_eq!(merged.text, "Drugi punkt zmieniony");

    // 8. moveBlock up and down
    let pos_before = st.blocks.iter().position(|b| b.id == second_id).unwrap();
    let st = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "moveBlock", "blockId": second_id, "direction": "down" }),
    );
    let pos_after_down = st.blocks.iter().position(|b| b.id == second_id).unwrap();
    assert!(pos_after_down > pos_before);

    let st = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "moveBlock", "blockId": second_id, "direction": "up" }),
    );
    let pos_after_up = st.blocks.iter().position(|b| b.id == second_id).unwrap();
    assert_eq!(pos_after_up, pos_before);

    // 9. deleteBlock + undo + redo
    let source_before_delete = st.source.clone();
    let st_del = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "deleteBlock", "blockId": child_id }),
    );
    assert_eq!(st_del.blocks.len(), 4);
    assert!(!st_del.source.contains("Podpunkt żółty"));

    let st_undo = run_editor_cmd(&mut shell, "Plan.md", json!({ "type": "undo" }));
    assert_eq!(st_undo.blocks.len(), 5);
    assert_eq!(st_undo.source, source_before_delete);

    let st_redo = run_editor_cmd(&mut shell, "Plan.md", json!({ "type": "redo" }));
    assert_eq!(st_redo.blocks.len(), 4);
    assert!(!st_redo.source.contains("Podpunkt żółty"));

    // Confirm MemFs holds the exact redo state.
    let disk = String::from_utf8(fs.file("/vault/Plan.md").unwrap()).unwrap();
    assert_eq!(disk, st_redo.source);
}

#[test]
fn editor_edits_update_live_vault_index_backlinks_tags_tasks_and_search() {
    let (mut shell, _fs) = make_shell();

    // Append a block containing a [[wikilink]], a nested #tag, and a task.
    let _ = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({
            "type": "appendBlock",
            "text": "Sprawdzić [[Cel]] z żółwiem #rust/edytor 📅 2026-12-07",
            "isTask": true
        }),
    );

    // Backlinks on Cel.md immediately include Plan.md.
    let backlinks: PageBacklinksResult = serde_json::from_value(
        shell
            .handle_rpc("page.backlinks", json!({ "pageId": "Cel.md" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(backlinks.linked.len(), 1);
    assert_eq!(backlinks.linked[0].page_id, "Plan.md");

    // Tags include rust/edytor with parent rust.
    let tags: TagsListResult =
        serde_json::from_value(shell.handle_rpc("tags.list", json!({})).unwrap()).unwrap();
    let tag = tags.tags.iter().find(|t| t.name == "rust/edytor").unwrap();
    assert_eq!(tag.parent.as_deref(), Some("rust"));
    assert_eq!(tag.page_ids, vec!["Plan.md".to_string()]);

    // Tasks index picks up the new task.
    let tasks: TasksListResult = serde_json::from_value(
        shell
            .handle_rpc("tasks.list", json!({ "filter": "today" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(tasks.counts.today, 1);

    // Search finds the newly typed Polish diacritic word without diacritics.
    let search: SearchQueryResult = serde_json::from_value(
        shell
            .handle_rpc("search.query", json!({ "query": "zolwiem" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(search.results.len(), 1);
    assert_eq!(search.results[0].page_id, "Plan.md");

    // setMode switches outline -> document and writes `brulion: document` frontmatter.
    let doc_state = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "setMode", "mode": "document" }),
    );
    assert_eq!(doc_state.mode, NoteMode::Document);
    assert!(doc_state.source.contains("brulion: document"));

    // replaceSource replaces everything and clears old backlinks/tags, then undo restores them!
    let replaced = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "replaceSource", "source": "Zupełnie nowa treść bez linków.\n" }),
    );
    assert_eq!(replaced.blocks.len(), 1);
    assert_eq!(replaced.blocks[0].text, "Zupełnie nowa treść bez linków.");

    let backlinks_after: PageBacklinksResult = serde_json::from_value(
        shell
            .handle_rpc("page.backlinks", json!({ "pageId": "Cel.md" }))
            .unwrap(),
    )
    .unwrap();
    assert!(backlinks_after.linked.is_empty());

    let restored = run_editor_cmd(&mut shell, "Plan.md", json!({ "type": "undo" }));
    assert!(restored.source.contains("[[Cel]]"));
    let backlinks_restored: PageBacklinksResult = serde_json::from_value(
        shell
            .handle_rpc("page.backlinks", json!({ "pageId": "Cel.md" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(backlinks_restored.linked.len(), 1);
}
