//! End-to-end outliner & document editor tests verifying every `EditorCommand` variant
//! (`appendBlock`, `insertBlockAfter`, `updateBlock`, `splitBlock`, `mergeWithPrevious`,
//! `indentBlock`, `outdentBlock`, `moveBlock`, `deleteBlock`, `toggleBlockTask`,
//! `toggleBlockFold`, `undo`, `redo`, `setMode`, `replaceSource`), Markdown round-trip
//! persistence in `Vault`, and live incremental `VaultIndex` synchronization (backlinks, tags,
//! tasks, and search).

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, EditorBlockKind, EditorStateResult, JournalListResult, NoteMode, PageBacklinksResult,
    PageDetail, PlatformKind, SearchQueryResult, ShellConfig, TagsListResult, TasksListResult,
    UiLanguage,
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

#[test]
fn editor_blocks_expose_kind_and_list_marker_across_modes_and_rpcs() {
    let (mut shell, fs) = make_shell();
    fs.mkdir_p("/vault/journals");
    fs.write_file(
        "/vault/journals/2026-12-07.md",
        b"- Wpis dziennika z \xc4\x85\xc4\x87\xc4\x99\n1. Pierwszy krok\n",
        None,
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    let document_source = concat!(
        "---\n",
        "brulion: document\n",
        "---\n\n",
        "# Nagłówek z ąćęłńóśźż\n\n",
        "Zwykły akapit z żółwiem.\n\n",
        "- punkt jeden\n",
        "- punkt dwa\n",
        "  - zagnieżdżony\n",
        "* gwiazdka\n",
        "+ plusik\n",
        "- [ ] zadanie ąę\n\n",
        "1. numer\n",
        "2. drugi\n",
        "3) nawias\n\n",
        "> [!note] Uwaga\n",
        "> Treść z łódź\n\n",
        "> Zwykły cytat\n\n",
        "```rust\n",
        "let x = 1;\n",
        "```\n\n",
        "| Kol | Wart |\n",
        "| --- | --- |\n",
        "| a | 1 |\n\n",
        "---\n\n",
        "<div>surowy html</div>\n",
    );

    // 1. page.write populates kind + listMarker on the returned PageDetail blocks.
    let created = shell
        .handle_rpc("page.create", json!({ "title": "Dokument" }))
        .unwrap();
    let doc_page_id = created["id"].as_str().unwrap().to_string();
    let written_val = shell
        .handle_rpc(
            "page.write",
            json!({ "pageId": doc_page_id, "content": document_source }),
        )
        .unwrap();
    let written_blocks = written_val["blocks"].as_array().unwrap();
    // Verify JSON wire format: camelCase, listMarker omitted on non-list blocks, no frontmatter.
    assert!(
        written_blocks
            .iter()
            .all(|b| b.get("kind").and_then(|v| v.as_str()) != Some("frontmatter"))
    );
    assert_eq!(written_blocks[0]["kind"], json!("heading"));
    assert!(written_blocks[0].get("listMarker").is_none());
    assert_eq!(written_blocks[1]["kind"], json!("paragraph"));
    assert!(written_blocks[1].get("listMarker").is_none());

    let written: PageDetail = serde_json::from_value(written_val).unwrap();
    assert_eq!(written.mode, NoteMode::Document);

    let expected: Vec<(&str, EditorBlockKind, Option<&str>, u32)> = vec![
        ("# Nagłówek z ąćęłńóśźż", EditorBlockKind::Heading, None, 0),
        (
            "Zwykły akapit z żółwiem.",
            EditorBlockKind::Paragraph,
            None,
            0,
        ),
        ("punkt jeden", EditorBlockKind::ListItem, Some("-"), 0),
        ("punkt dwa", EditorBlockKind::ListItem, Some("-"), 0),
        ("zagnieżdżony", EditorBlockKind::ListItem, Some("-"), 1),
        ("gwiazdka", EditorBlockKind::ListItem, Some("*"), 0),
        ("plusik", EditorBlockKind::ListItem, Some("+"), 0),
        ("zadanie ąę", EditorBlockKind::ListItem, Some("-"), 0),
        ("numer", EditorBlockKind::ListItem, Some("1."), 0),
        ("drugi", EditorBlockKind::ListItem, Some("2."), 0),
        ("nawias", EditorBlockKind::ListItem, Some("3)"), 0),
        (
            "> [!note] Uwaga\n> Treść z łódź",
            EditorBlockKind::Callout,
            None,
            0,
        ),
        ("> Zwykły cytat", EditorBlockKind::Quote, None, 0),
        ("```rust\nlet x = 1;\n```", EditorBlockKind::Code, None, 0),
        (
            "| Kol | Wart |\n| --- | --- |\n| a | 1 |",
            EditorBlockKind::Table,
            None,
            0,
        ),
        ("---", EditorBlockKind::Rule, None, 0),
        ("<div>surowy html</div>", EditorBlockKind::Html, None, 0),
    ];

    assert_eq!(written.blocks.len(), expected.len());
    for (block, (text, kind, marker, indent)) in written.blocks.iter().zip(expected.iter()) {
        assert_eq!(block.text, *text);
        assert_eq!(block.kind, Some(*kind), "block text={}", block.text);
        assert_eq!(
            block.list_marker.as_deref(),
            *marker,
            "block text={}",
            block.text
        );
        assert_eq!(block.indent, *indent, "block text={}", block.text);
    }
    let task_block = written
        .blocks
        .iter()
        .find(|b| b.text == "zadanie ąę")
        .unwrap();
    assert_eq!(task_block.is_task, Some(true));
    assert_eq!(task_block.kind, Some(EditorBlockKind::ListItem));
    assert_eq!(task_block.list_marker.as_deref(), Some("-"));

    // 2. page.read returns the same kind + listMarker metadata.
    let fetched: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": doc_page_id }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(fetched.blocks.len(), expected.len());
    assert_eq!(fetched.blocks[8].kind, Some(EditorBlockKind::ListItem));
    assert_eq!(fetched.blocks[8].list_marker.as_deref(), Some("1."));
    assert_eq!(fetched.blocks[9].list_marker.as_deref(), Some("2."));
    assert_eq!(fetched.blocks[11].kind, Some(EditorBlockKind::Callout));

    // 3. editor.command outcomes also populate kind + listMarker.
    let after_cmd = run_editor_cmd(
        &mut shell,
        &doc_page_id,
        json!({ "type": "toggleBlockTask", "blockId": task_block.id }),
    );
    let toggled = after_cmd
        .blocks
        .iter()
        .find(|b| b.id == task_block.id)
        .unwrap();
    assert!(toggled.text.starts_with("zadanie ąę"));
    assert_eq!(toggled.done, Some(true));
    assert_eq!(toggled.kind, Some(EditorBlockKind::ListItem));
    assert_eq!(toggled.list_marker.as_deref(), Some("-"));

    // 4. Outline-mode page still reports kind + listMarker.
    let outline: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": "Plan.md" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(outline.mode, NoteMode::Outline);
    assert_eq!(outline.blocks.len(), 3);
    for blk in &outline.blocks {
        assert_eq!(blk.kind, Some(EditorBlockKind::ListItem));
        assert_eq!(blk.list_marker.as_deref(), Some("-"));
    }

    // 5. journal.list populates kind + listMarker on journal day blocks.
    let journal: JournalListResult =
        serde_json::from_value(shell.handle_rpc("journal.list", json!({})).unwrap()).unwrap();
    let today_day = journal
        .days
        .iter()
        .find(|d| d.date == "2026-12-07")
        .expect("today journal day");
    assert_eq!(today_day.blocks.len(), 2);
    assert_eq!(today_day.blocks[0].kind, Some(EditorBlockKind::ListItem));
    assert_eq!(today_day.blocks[0].list_marker.as_deref(), Some("-"));
    assert_eq!(today_day.blocks[1].kind, Some(EditorBlockKind::ListItem));
    assert_eq!(today_day.blocks[1].list_marker.as_deref(), Some("1."));
}

#[test]
fn spell_rpc_loads_iso8859_2_hunspell_directory_and_never_marks_without_dictionary() {
    use brulion_app_shell::{
        SpellCheckResult, SpellConfigResult, SpellSuggestPlan, SpellSuggestResult,
    };
    use brulion_spell::encode_dictionary_text;

    // 1. Without any dictionary directory configured, spell checking defaults to disabled and
    //    reports zero marks even if explicitly enabled.
    let (mut shell_no_dict, _fs) = make_shell();
    let cfg_empty: SpellConfigResult = serde_json::from_value(
        shell_no_dict
            .handle_rpc("spell.getConfig", json!({}))
            .unwrap(),
    )
    .unwrap();
    assert!(!cfg_empty.enabled);
    assert!(!cfg_empty.available);
    assert!(cfg_empty.dictionaries.iter().all(|d| !d.available));

    let enabled_cfg: SpellConfigResult = serde_json::from_value(
        shell_no_dict
            .handle_rpc("spell.setConfig", json!({ "enabled": true }))
            .unwrap(),
    )
    .unwrap();
    assert!(enabled_cfg.enabled);
    let no_dict_check: SpellCheckResult = serde_json::from_value(
        shell_no_dict
            .handle_rpc(
                "spell.check",
                json!({
                    "text": "Na komputerze napisałem dzisiejszy Konspekt za pomocą Wydatki",
                    "languages": ["pl"]
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(no_dict_check.marks.is_empty());
    let no_dict_suggest: SpellSuggestResult = serde_json::from_value(
        shell_no_dict
            .handle_rpc(
                "spell.suggest",
                json!({ "word": "bląd", "languages": ["pl"] }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(no_dict_suggest.suggestions.is_empty());

    // 2. With a real ISO8859-2 Polish Hunspell dictionary discovered from disk via ShellConfig,
    //    spell checking defaults to enabled, accepts inflected Polish words, and flags real typos.
    let dict_dir = std::env::temp_dir().join(format!(
        "brulion-app-shell-spell-rpc-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dict_dir);
    std::fs::create_dir_all(&dict_dir).unwrap();

    let aff_utf8 = "\
SET ISO8859-2
TRY aąbcćdeęfghijklłmnńoópqrsśtuvwxyzźż

SFX R Y 1
SFX R 0 ze r

SFX P Y 1
SFX P 0 ą c

SFX W Y 1
SFX W ek ki ek
";
    let dic_utf8 = "\
6
komputer/R
pomoc/P
wydatek/W
dzisiejszy
błąd
zażółć
";
    std::fs::write(
        dict_dir.join("pl_PL.aff"),
        encode_dictionary_text(aff_utf8, b"ISO8859-2").unwrap(),
    )
    .unwrap();
    std::fs::write(
        dict_dir.join("pl_PL.dic"),
        encode_dictionary_text(dic_utf8, b"ISO8859-2").unwrap(),
    )
    .unwrap();

    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Konspekt.md", b"- Start\n", None);
    let dt = jiff::civil::date(2026, 12, 7).at(10, 30, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_796_639_400_000));
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            spell_dictionary_dirs: vec![dict_dir.to_string_lossy().into_owned()],
            ..ShellConfig::default()
        },
    );

    let cfg: SpellConfigResult =
        serde_json::from_value(shell.handle_rpc("spell.getConfig", json!({})).unwrap()).unwrap();
    assert!(cfg.enabled);
    assert!(cfg.available);
    let pl = cfg
        .dictionaries
        .iter()
        .find(|d| d.language == "pl")
        .unwrap();
    assert!(pl.available);
    assert_eq!(pl.dictionary_name.as_deref(), Some("pl_PL"));

    let checked: SpellCheckResult = serde_json::from_value(
        shell
            .handle_rpc(
                "spell.check",
                json!({
                    "text": "komputerze Konspekt Wydatki dzisiejszy pomocą bląd zażułć Syncthing",
                    "languages": ["pl"]
                }),
            )
            .unwrap(),
    )
    .unwrap();
    let words: Vec<&str> = checked.marks.iter().map(|m| m.word.as_str()).collect();
    assert_eq!(words, vec!["bląd", "zażułć", "Syncthing"]);
    // The marks carry no corrections: `spell.suggest` gives them for one word on demand.
    let checked_json = shell
        .handle_rpc(
            "spell.check",
            json!({ "text": "bląd", "languages": ["pl"] }),
        )
        .unwrap();
    assert_eq!(
        checked_json["marks"][0],
        json!({ "from": 0, "to": 4, "word": "bląd" })
    );
    for (typo, right) in [("bląd", "błąd"), ("zażułć", "zażółć")] {
        let suggested: SpellSuggestResult = serde_json::from_value(
            shell
                .handle_rpc(
                    "spell.suggest",
                    json!({ "word": typo, "languages": ["pl"] }),
                )
                .unwrap(),
        )
        .unwrap();
        assert_eq!(suggested.word, typo);
        assert!(
            suggested.suggestions.iter().any(|s| s == right),
            "{right} for {typo}: {:?}",
            suggested.suggestions
        );
        // The same answer in two steps (as the desktop app runs it, the search without the
        // shell), then remembered.
        let job = match shell
            .plan_spell_suggest(json!({ "word": typo, "languages": ["pl", "en"] }))
            .unwrap()
        {
            SpellSuggestPlan::Compute(job) => job,
            SpellSuggestPlan::Ready(r) => panic!("pl+en not asked yet: {r:?}"),
        };
        let found = job.run();
        let two_steps: SpellSuggestResult =
            serde_json::from_value(shell.finish_spell_suggest(job, found).unwrap()).unwrap();
        assert_eq!(two_steps.suggestions, suggested.suggestions);
        assert!(matches!(
            shell
                .plan_spell_suggest(json!({ "word": typo, "languages": ["pl", "en"] }))
                .unwrap(),
            SpellSuggestPlan::Ready(_)
        ));
    }
    let empty = shell
        .handle_rpc("spell.suggest", json!({ "word": "  " }))
        .unwrap_err();
    assert_eq!(
        empty.code,
        brulion_app_shell::RpcError::invalid_params("").code
    );
    assert!(shell.handle_rpc("spell.suggest", json!({})).is_err());

    // Notebook dictionary + ignore list still work over RPC.
    let after_add: SpellConfigResult = serde_json::from_value(
        shell
            .handle_rpc("spell.addWord", json!({ "word": "Syncthing" }))
            .unwrap(),
    )
    .unwrap();
    assert!(after_add.dictionary_words.iter().any(|w| w == "Syncthing"));
    let _ = shell
        .handle_rpc("spell.ignoreWord", json!({ "word": "bląd" }))
        .unwrap();

    let rechecked: SpellCheckResult = serde_json::from_value(
        shell
            .handle_rpc(
                "spell.check",
                json!({
                    "text": "komputerze bląd zażułć Syncthing",
                    "languages": ["pl"]
                }),
            )
            .unwrap(),
    )
    .unwrap();
    let rechecked_words: Vec<&str> = rechecked.marks.iter().map(|m| m.word.as_str()).collect();
    assert_eq!(rechecked_words, vec!["zażułć"]);

    // The app is locked, or the notebook closed, while a search runs without the shell: its
    // answer is refused, and nothing of the closed notebook's words is kept.
    let job_for = |shell: &mut AppShell, word: &str| match shell
        .plan_spell_suggest(json!({ "word": word, "languages": ["pl"] }))
        .unwrap()
    {
        SpellSuggestPlan::Compute(job) => job,
        SpellSuggestPlan::Ready(r) => panic!("{word} not asked yet: {r:?}"),
    };
    let code_of =
        |reply: Result<serde_json::Value, brulion_app_shell::RpcError>| reply.unwrap_err().code;
    shell
        .handle_rpc("lock.configure", json!({ "newPassphrase": "źdźbło-4829" }))
        .unwrap();
    let job = job_for(&mut shell, "komputrze");
    let found = job.run();
    shell.handle_rpc("lock.lock", json!({})).unwrap();
    assert_eq!(
        code_of(shell.finish_spell_suggest(job, found)),
        brulion_app_shell::RpcError::locked("").code
    );
    shell
        .handle_rpc("lock.unlock", json!({ "passphrase": "źdźbło-4829" }))
        .unwrap();

    let job = job_for(&mut shell, "pomcą");
    let found = job.run();
    shell.handle_rpc("vault.close", json!({})).unwrap();
    assert_eq!(
        code_of(shell.finish_spell_suggest(job, found)),
        brulion_app_shell::RpcError::vault_not_open().code
    );
    let closed: SpellConfigResult =
        serde_json::from_value(shell.handle_rpc("spell.getConfig", json!({})).unwrap()).unwrap();
    assert!(closed.dictionary_words.is_empty(), "{closed:?}");

    // Opened (and unlocked) again, the notebook still has its personal dictionary.
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();
    shell
        .handle_rpc("lock.unlock", json!({ "passphrase": "źdźbło-4829" }))
        .unwrap();
    let again: SpellConfigResult =
        serde_json::from_value(shell.handle_rpc("spell.getConfig", json!({})).unwrap()).unwrap();
    assert_eq!(again.dictionary_words, ["Syncthing"]);

    let _ = std::fs::remove_dir_all(&dict_dir);
}

/// Another program (an editor, Syncthing) changes a page while it is open: the desktop shell
/// refreshes the notebook (`open_vault` again, as its folder watcher does). The blocks the change
/// left alone keep their ids — the block being typed into stays the same block, with what was
/// typed — and an edit of one of them after the refresh keeps the change from outside.
#[test]
fn a_change_from_outside_keeps_the_ids_of_untouched_blocks_and_their_edits_keep_it() {
    let (mut shell, fs) = make_shell();
    let open: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc("editor.open", json!({ "pageId": "Plan.md" }))
            .unwrap(),
    )
    .unwrap();
    let second_id = open.blocks[1].id.clone();
    let third_id = open.blocks[2].id.clone();

    fs.write_file(
        "/vault/Plan.md",
        b"- Pierwszy punkt z dysku \xc5\xbc\xc3\xb3\xc5\x82w\n- Drugi punkt\n- Trzeci punkt\n- Czwarty z dysku\n",
        None,
    );
    shell.open_vault("/vault").unwrap();

    let read: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc("editor.open", json!({ "pageId": "Plan.md" }))
            .unwrap(),
    )
    .unwrap();
    let texts: Vec<&str> = read.blocks.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Pierwszy punkt z dysku żółw",
            "Drugi punkt",
            "Trzeci punkt",
            "Czwarty z dysku"
        ]
    );
    assert_eq!(read.blocks[1].id, second_id);
    assert_eq!(read.blocks[2].id, third_id);

    // What was typed into the second block meanwhile is saved into it, beside the change.
    run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "updateBlock", "blockId": second_id, "text": "Drugi punkt — moje" }),
    );
    assert_eq!(
        String::from_utf8(fs.file("/vault/Plan.md").unwrap()).unwrap(),
        "- Pierwszy punkt z dysku żółw\n- Drugi punkt — moje\n- Trzeci punkt\n- Czwarty z dysku\n"
    );
}

/// Another program changes the very block that is being typed into. The block is still that
/// block (its editor stays open), and what was typed into it — sent with the text the typing
/// began from — is not written over the change: both are kept, the typing in a block of its own
/// right below, and the answer says which.
#[test]
fn typing_into_the_very_block_another_program_changed_is_kept_beside_it() {
    let (mut shell, fs) = make_shell();
    let open: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc("editor.open", json!({ "pageId": "Plan.md" }))
            .unwrap(),
    )
    .unwrap();
    let second = open.blocks[1].clone();
    assert_eq!(second.text, "Drugi punkt");

    fs.write_file(
        "/vault/Plan.md",
        "- Pierwszy punkt\n- Drugi punkt z dysku: żółw\n- Trzeci punkt\n".as_bytes(),
        None,
    );
    shell.open_vault("/vault").unwrap();
    let read: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc("editor.open", json!({ "pageId": "Plan.md" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(read.blocks[1].id, second.id);
    assert_eq!(read.blocks[1].text, "Drugi punkt z dysku: żółw");
    assert_eq!(read.draft_kept_as, None);

    let state = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({
            "type": "updateBlock",
            "blockId": second.id,
            "text": "Drugi punkt — moje",
            "baseText": "Drugi punkt"
        }),
    );
    assert_eq!(
        String::from_utf8(fs.file("/vault/Plan.md").unwrap()).unwrap(),
        "- Pierwszy punkt\n- Drugi punkt z dysku: żółw\n- Drugi punkt — moje\n- Trzeci punkt\n"
    );
    assert_eq!(state.blocks.len(), 4);
    assert_eq!(state.blocks[1].id, second.id);
    assert_eq!(
        state.draft_kept_as.as_deref(),
        Some(state.blocks[2].id.as_str())
    );
    assert_eq!(state.blocks[2].text, "Drugi punkt — moje");

    // Typing on from what the block reads now is an ordinary edit of it.
    let state = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({
            "type": "updateBlock",
            "blockId": second.id,
            "text": "Drugi punkt z dysku: żółw i gęś",
            "baseText": "Drugi punkt z dysku: żółw"
        }),
    );
    assert_eq!(state.draft_kept_as, None);
    assert_eq!(
        String::from_utf8(fs.file("/vault/Plan.md").unwrap()).unwrap(),
        "- Pierwszy punkt\n- Drugi punkt z dysku: żółw i gęś\n- Drugi punkt — moje\n- Trzeci punkt\n"
    );
}

#[test]
fn a_task_block_says_the_same_words_as_the_task_in_the_list() {
    let (mut shell, fs) = make_shell();
    // Metadata of every kind the parser takes out of a task's words, some of it written against a
    // word, and text that only looks like metadata.
    fs.write_file(
        "/vault/Zadania.md",
        "- [ ] Zażółcić gęślą jaźń\n\
         - TODO Podlać kwiaty SCHEDULED: <2026-10-15 Thu>\n\
         - TODO Oddać książki DEADLINE: <2026-10-16 Fri>\n\
         - [ ] Napisać %%o tym w mailu%% w poniedziałek\n\
         - [ ] Zadzwonić📅 2026-10-15\n\
         - [ ] Zapłacić%%tajne%%\n\
         - [ ] [#A]Wysłać paczkę do Łodzi\n\
         - [ ] Raport — łódź 🆔 b2 ⛔ c3,d4 🔁 every week 📅 2099-12-30 #raport\n\
         - [ ] Napisać — nowy artykuł (pilne) o **ogrodzie** w [[Cel]]\n\
         - [ ] 📅 2026-12-24\n\
         - zwykły punkt\n"
            .as_bytes(),
        None,
    );
    shell.open_vault("/vault").unwrap();

    let state: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc("editor.blocks", json!({ "pageId": "Zadania.md" }))
            .unwrap(),
    )
    .unwrap();
    let list: TasksListResult = serde_json::from_value(
        shell
            .handle_rpc("tasks.list", json!({ "filter": "all" }))
            .unwrap(),
    )
    .unwrap();

    let listed: Vec<_> = list
        .sections
        .iter()
        .flat_map(|section| &section.items)
        .filter(|task| task.page_id == "Zadania.md")
        .collect();
    assert_eq!(listed.len(), 10);
    for task in listed {
        let block = state
            .blocks
            .iter()
            .find(|b| {
                b.line
                    .is_some_and(|l| task.id == format!("Zadania.md#L{l}"))
            })
            .unwrap_or_else(|| panic!("no block of {}", task.id));
        assert_eq!(block.task_text.as_deref(), Some(task.text.as_str()));
    }

    let words = |line: usize| state.blocks[line].task_text.as_deref();
    assert_eq!(words(1), Some("Podlać kwiaty"));
    assert_eq!(words(3), Some("Napisać w poniedziałek"));
    assert_eq!(words(4), Some("Zadzwonić"));
    assert_eq!(words(5), Some("Zapłacić"));
    assert_eq!(words(6), Some("Wysłać paczkę do Łodzi"));
    assert_eq!(state.blocks[10].text, "zwykły punkt");
    assert_eq!(words(10), None);
}

#[test]
fn a_task_block_does_not_take_the_words_of_a_task_that_was_on_its_line_before() {
    let (mut shell, fs) = make_shell();
    fs.write_file(
        "/vault/Zadania.md",
        "- [ ] Kupić mąkę\n- [ ] Odebrać żółwia\n".as_bytes(),
        None,
    );
    shell.open_vault("/vault").unwrap();
    // Another program removes the first task; nothing has told the index yet.
    fs.write_file(
        "/vault/Zadania.md",
        "- [ ] Odebrać żółwia\n".as_bytes(),
        None,
    );

    let state: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc("editor.blocks", json!({ "pageId": "Zadania.md" }))
            .unwrap(),
    )
    .unwrap();

    assert_eq!(state.blocks[0].text, "Odebrać żółwia");
    assert_ne!(state.blocks[0].task_text.as_deref(), Some("Kupić mąkę"));
}

// ── What the outliner's Vim keys (`o`, `O`, `dd`) ask of the shell ───────────────────────────────

fn shell_with_note(file: &str, content: &str) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(&format!("/vault/{file}"), content.as_bytes(), None);
    let dt = jiff::civil::date(2026, 12, 22).at(9, 0, 0, 0);
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        Arc::new(FixedClock::new(dt, 1_797_930_000_000)),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    (shell, fs)
}

fn open_note(shell: &mut AppShell, file: &str) -> EditorStateResult {
    serde_json::from_value(
        shell
            .handle_rpc("editor.open", json!({ "pageId": file }))
            .unwrap(),
    )
    .unwrap()
}

fn source_of(fs: &MemFs, file: &str) -> String {
    String::from_utf8(fs.file(&format!("/vault/{file}")).unwrap()).unwrap()
}

/// `O` (Vim) on a block: `insertBlockBefore` puts a block right above it in one undo step. The
/// block stays what it was (id, children, fold), whatever kind of block it is and with or without
/// a title heading above it.
#[test]
fn insert_block_before_lands_above_the_block_in_one_undo_step() {
    for (file, content, target, expected) in [
        (
            "Plan.md",
            "- Wiersz A\n\t- dziecko\n- Wiersz B\n",
            "Wiersz A",
            "- Nad żółw\n- Wiersz A\n\t- dziecko\n- Wiersz B\n",
        ),
        (
            "Plan.md",
            "# Plan\n\n- Wiersz A\n- Wiersz B\n",
            "Wiersz A",
            "# Plan\n\n- Nad żółw\n- Wiersz A\n- Wiersz B\n",
        ),
        (
            "Plan.md",
            "---\nmode: outline\n---\n# Plan\n\n- Wiersz A\n- Wiersz B\n",
            "Wiersz B",
            "---\nmode: outline\n---\n# Plan\n\n- Wiersz A\n- Nad żółw\n- Wiersz B\n",
        ),
        (
            "Dok.md",
            "Akapit pierwszy\n\nAkapit drugi\n",
            "Akapit pierwszy",
            "Nad żółw\n\nAkapit pierwszy\n\nAkapit drugi\n",
        ),
    ] {
        let (mut shell, fs) = shell_with_note(file, content);
        let opened = open_note(&mut shell, file);
        let block = opened
            .blocks
            .iter()
            .find(|b| b.text == target)
            .unwrap()
            .clone();
        let added = run_editor_cmd(
            &mut shell,
            file,
            json!({
                "type": "insertBlockBefore",
                "beforeBlockId": block.id,
                "text": "Nad żółw",
                "indent": block.indent,
                "isTask": false,
            }),
        );
        assert_eq!(source_of(&fs, file), expected, "{file}");
        let at = added.blocks.iter().position(|b| b.id == block.id).unwrap();
        assert_eq!(
            added.blocks[at].text, block.text,
            "{file}: the block is untouched"
        );
        let focus = added.focus.unwrap();
        assert_eq!(
            (focus.block_id, focus.offset),
            (added.blocks[at - 1].id.clone(), 8),
            "{file}: the caret goes to the end of the new block, right above it"
        );
        let undone = run_editor_cmd(&mut shell, file, json!({ "type": "undo" }));
        assert_eq!(undone.source, content, "{file}: one undo takes it back");
    }
}

/// `dd` takes one block out and lifts its children one level; the file says it exactly and reads
/// back as it was shown. A folded block takes the children it hides. One undo brings it back.
#[test]
fn deleting_one_block_lifts_its_children_and_a_folded_one_takes_them_along() {
    let source = "- Rodzic\n\t- Dziecko 1\n\t\t- Wnuk\n\t- Dziecko 2\n- Drugi\n";
    let (mut shell, fs) = shell_with_note("Plan.md", source);
    let parent = open_note(&mut shell, "Plan.md").blocks[0].id.clone();
    let deleted = run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "deleteBlock", "blockId": parent }),
    );
    let expected = "- Dziecko 1\n\t- Wnuk\n- Dziecko 2\n- Drugi\n";
    assert_eq!(source_of(&fs, "Plan.md"), expected);
    let shown: Vec<(String, u32)> = deleted
        .blocks
        .iter()
        .map(|b| (b.text.clone(), b.indent))
        .collect();
    assert_eq!(
        shown,
        vec![
            ("Dziecko 1".to_string(), 0),
            ("Wnuk".to_string(), 1),
            ("Dziecko 2".to_string(), 0),
            ("Drugi".to_string(), 0)
        ]
    );
    let (mut again, _) = shell_with_note("Plan.md", expected);
    let reread: Vec<(String, u32)> = open_note(&mut again, "Plan.md")
        .blocks
        .iter()
        .map(|b| (b.text.clone(), b.indent))
        .collect();
    assert_eq!(shown, reread);
    let undone = run_editor_cmd(&mut shell, "Plan.md", json!({ "type": "undo" }));
    assert_eq!(undone.source, source);

    // A parent that has a block before it: its children do not become that block's.
    let (mut shell, fs) = shell_with_note("Plan.md", "- Przed\n- Rodzic\n\t- Dziecko\n- Po\n");
    let parent = open_note(&mut shell, "Plan.md").blocks[1].id.clone();
    run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "deleteBlock", "blockId": parent }),
    );
    assert_eq!(source_of(&fs, "Plan.md"), "- Przed\n- Dziecko\n- Po\n");

    // Folded: the hidden children go with it.
    let (mut shell, fs) = shell_with_note("Plan.md", source);
    let parent = open_note(&mut shell, "Plan.md").blocks[0].id.clone();
    run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "toggleBlockFold", "blockId": parent }),
    );
    run_editor_cmd(
        &mut shell,
        "Plan.md",
        json!({ "type": "deleteBlock", "blockId": parent }),
    );
    assert_eq!(source_of(&fs, "Plan.md"), "- Drugi\n");
}

/// A change that could not be written is none: every block has its id still, and the undo its steps.
#[test]
fn a_command_that_cannot_be_written_leaves_the_blocks_and_the_undo_as_they_were() {
    let (mut shell, fs) = make_shell();
    let on_disk = || String::from_utf8(fs.file("/vault/Plan.md").unwrap()).unwrap();
    let note = on_disk();
    let row = |text: &str, indent: u32, old: Option<&str>| {
        let instead_of = old.map(|id| json!({ "blockId": id, "reads": "Kup żółty ser" }));
        json!({
            "type": "appendBlock", "text": text, "indent": indent, "isTask": false,
            "insteadOf": instead_of,
        })
    };
    let saved = run_editor_cmd(&mut shell, "Plan.md", row("Kup żółty ser", 0, None));
    let old = saved.focus.clone().expect("the new block").block_id;
    let ids = |state: &EditorStateResult| -> Vec<String> {
        state.blocks.iter().map(|block| block.id.clone()).collect()
    };

    fs.set_syncs(true);
    fs.set_fail_syncs(true);
    let refused = [
        row("Kup żółty ser i gęś", 1, Some(&old)),
        json!({ "type": "deleteBlock", "blockId": old }),
        json!({ "type": "splitBlock", "blockId": old, "offset": 3 }),
    ];
    for command in refused {
        let params = json!({ "pageId": "Plan.md", "command": command });
        let err = shell.handle_rpc("editor.command", params).unwrap_err();
        assert_eq!(err.code, "io_error", "{command}");
        assert_eq!(on_disk(), saved.source, "{command}");
    }
    fs.set_fail_syncs(false);

    let read = shell.handle_rpc("editor.open", json!({ "pageId": "Plan.md" }));
    let read: EditorStateResult = serde_json::from_value(read.unwrap()).unwrap();
    assert_eq!(ids(&read), ids(&saved));
    // Sent again, the row is there once; and one undo brings its block back.
    let command = row("Kup żółty ser i gęś", 1, Some(&old));
    let moved = run_editor_cmd(&mut shell, "Plan.md", command);
    assert_eq!(moved.source, format!("{note}\t- Kup żółty ser i gęś\n"));
    let undone = run_editor_cmd(&mut shell, "Plan.md", json!({ "type": "undo" }));
    assert_eq!(undone.source, saved.source);
    let undone = run_editor_cmd(&mut shell, "Plan.md", json!({ "type": "undo" }));
    assert_eq!(undone.source, note);
}

/// The answer names what the command did to the blocks, and not what the file had by then.
#[test]
fn an_answer_names_the_changes_of_its_own_command_alone() {
    let (mut shell, fs) = make_shell();
    let page: PageDetail = serde_json::from_value(
        shell
            .handle_rpc("page.read", json!({ "pageId": "Plan.md" }))
            .unwrap(),
    )
    .unwrap();
    let id = |row: usize| page.blocks[row].id.clone();
    fs.write_file(
        "/vault/Plan.md",
        "- Pierwszy punkt\n- Drugi punkt\n- Cudzy żółw\n".as_bytes(),
        None,
    );
    let split = json!({ "type": "splitBlock", "blockId": id(1), "offset": 5 });
    let answer = run_editor_cmd(&mut shell, "Plan.md", split);
    assert_eq!(answer.blocks[3].text, "Cudzy żółw");
    let named: Vec<_> = answer
        .changes
        .iter()
        .map(|c| (c.block_id.clone(), c.from.as_deref(), c.to.as_deref()))
        .collect();
    let made = answer.blocks[2].id.clone();
    let rest = answer.blocks[2].text.as_str();
    assert_eq!(
        named,
        [
            (id(1), Some("Drugi punkt"), Some("Drugi")),
            (made, None, Some(rest)),
        ]
    );
    // A page that is only read has none, and neither does a block that is folded.
    let fold = json!({ "type": "toggleBlockFold", "blockId": id(0) });
    assert_eq!(run_editor_cmd(&mut shell, "Plan.md", fold).changes, []);
    // The first change of a day that has no note.
    let day = "journals/2026-12-07.md";
    let append = json!({ "type": "appendBlock", "text": "gęś" });
    let answer = run_editor_cmd(&mut shell, day, append);
    let added = answer.changes.last().expect("the block added");
    assert_eq!(
        (added.from.as_deref(), added.to.as_deref()),
        (None, Some("gęś"))
    );
}
