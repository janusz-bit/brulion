//! Performance and correctness regression tests for single-block updates (`updateBlock`)
//! inside large (5,000-block) notes.

use std::sync::Arc;
use std::time::Instant;

use brulion_app_shell::{
    AppShell, EditorBlockKind, EditorStateResult, PlatformKind, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::json;

fn build_large_note(block_count: usize) -> String {
    let mut out = String::with_capacity(block_count * 72);
    for i in 0..block_count {
        match i % 10 {
            0 => out.push_str(&format!(
                "- [ ] Zadanie {i}: zażółć gęślą jaźń [[Projekty/Dom]] #praca 📅 2026-12-28 🆔 t{i}\n"
            )),
            1 => out.push_str(&format!(
                "  - Podpunkt {i} z polskimi znakami ąćęłńóśźż i linkiem [[Notatka {i}]] #żółw\n"
            )),
            2 => out.push_str(&format!(
                "    - Szczegół {i}: [[Cel]] oraz #tag{m}\n",
                m = i % 20
            )),
            3 => out.push_str(&format!(
                "- [x] Ukończone zadanie {i} ✅ 2026-12-20 🆔 done{i}\n"
            )),
            4 => out.push_str(&format!(
                "- [ ] Zależne zadanie {i} ⛔ done{prev} #kolejka\n",
                prev = i - 1
            )),
            5 => out.push_str(&format!(
                "- Zwykły punkt {i}: król Karol kupił królowej Karolinie korale koloru koralowego\n"
            )),
            6 => out.push_str(&format!("\n## Sekcja {i} — Źródła i łączność\n\n")),
            7 => out.push_str(&format!(
                "Akapit {i} z tekstem ąćęłńóśźż, linkiem [[Sekcja {i}]] i #notatki.\n\n"
            )),
            8 => out.push_str(&format!(
                "- Punkt listy {i} z `kodem` i **wyróżnieniem** oraz [[Cel|Alias]]\n"
            )),
            _ => out.push_str(&format!(
                "  - Zagnieżdżony element {i} z datą 2026-12-29 i #brulion\n"
            )),
        }
    }
    out
}

fn make_large_shell(source: &str) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Duza.md", source.as_bytes(), None);
    fs.write_file("/vault/Cel.md", b"- Cel\n", None);

    let dt = jiff::civil::date(2026, 12, 29).at(12, 0, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_798_542_000_000));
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

fn run_editor_cmd(shell: &mut AppShell, command: serde_json::Value) -> EditorStateResult {
    let val = shell
        .handle_rpc(
            "editor.command",
            json!({ "pageId": "Duza.md", "command": command }),
        )
        .unwrap();
    serde_json::from_value(val).unwrap()
}

#[test]
fn update_block_in_5000_block_note_is_fast_end_to_end() {
    let source = build_large_note(5_000);
    let (mut shell, _fs) = make_large_shell(&source);

    let t_open = Instant::now();
    let open: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc("editor.open", json!({ "pageId": "Duza.md" }))
            .unwrap(),
    )
    .unwrap();
    let open_ms = t_open.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(open.blocks.len(), 5_000);

    let target = &open.blocks[2_500];
    let target_id = target.id.clone();
    let base_text = target.text.clone();

    let t1 = Instant::now();
    let res1 = run_editor_cmd(
        &mut shell,
        json!({
            "type": "updateBlock",
            "blockId": target_id,
            "text": format!("{base_text} — pierwsza zmiana ąćęłńóśźż"),
            "baseText": base_text,
        }),
    );
    let update1_ms = t1.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(res1.blocks.len(), 5_000);
    assert_eq!(res1.blocks[2_500].id, target_id);
    assert_eq!(res1.changes.len(), 1);
    assert_eq!(res1.changes[0].block_id, target_id);

    let base2 = res1.blocks[2_500].text.clone();
    let t2 = Instant::now();
    let res2 = run_editor_cmd(
        &mut shell,
        json!({
            "type": "updateBlock",
            "blockId": target_id,
            "text": format!("{base2}!"),
            "baseText": base2,
        }),
    );
    let update2_ms = t2.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(res2.changes.len(), 1);

    let other = &open.blocks[4_995];
    let t3 = Instant::now();
    let res3 = run_editor_cmd(
        &mut shell,
        json!({
            "type": "updateBlock",
            "blockId": other.id,
            "text": format!("{} — końcowa zmiana", other.text),
            "baseText": other.text,
        }),
    );
    let update3_ms = t3.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(res3.changes.len(), 1);
    assert_eq!(res3.changes[0].block_id, other.id);

    eprintln!(
        "E2E 5000 blocks: open={open_ms:.2}ms, update1={update1_ms:.2}ms, update2={update2_ms:.2}ms, update3={update3_ms:.2}ms"
    );

    // Before the fix each updateBlock took ~1,350 ms in debug builds due to O(N^2) loops in
    // `to_editor_blocks` and full-document normalisations in `BlockDocument::set_body`.
    // Keep a generous CI-safe ceiling (<300 ms per E2E RPC including vault write & re-index).
    assert!(
        update1_ms < 300.0 && update2_ms < 300.0 && update3_ms < 300.0,
        "E2E updateBlock on 5,000 blocks too slow: update1={update1_ms:.2}ms, update2={update2_ms:.2}ms, update3={update3_ms:.2}ms"
    );
}

#[test]
fn update_block_edge_cases_in_5000_block_note_preserve_structure_uids_conflicts_and_undo() {
    let source = build_large_note(5_000);
    let (mut shell, fs) = make_large_shell(&source);

    let open: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc("editor.open", json!({ "pageId": "Duza.md" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(open.blocks.len(), 5_000);

    // 1. Plain text edit with Polish diacritics preserves UID and neighbours.
    let plain_idx = 2_505;
    let plain_id = open.blocks[plain_idx].id.clone();
    let plain_base = open.blocks[plain_idx].text.clone();
    let neighbour_before = open.blocks[plain_idx + 1].clone();
    let st = run_editor_cmd(
        &mut shell,
        json!({
            "type": "updateBlock",
            "blockId": plain_id,
            "text": "Zażółć gęślą jaźń — ĄĆĘŁŃÓŚŹŻ",
            "baseText": plain_base,
        }),
    );
    assert_eq!(st.blocks.len(), 5_000);
    assert_eq!(st.blocks[plain_idx].id, plain_id);
    assert_eq!(st.blocks[plain_idx].text, "Zażółć gęślą jaźń — ĄĆĘŁŃÓŚŹŻ");
    assert_eq!(st.blocks[plain_idx + 1].id, neighbour_before.id);
    assert_eq!(st.blocks[plain_idx + 1].text, neighbour_before.text);
    assert_eq!(st.draft_kept_as, None);

    // 2. Adding a task marker to a plain list item, then removing it via follow-up edit.
    let st = run_editor_cmd(
        &mut shell,
        json!({
            "type": "updateBlock",
            "blockId": plain_id,
            "text": "[ ] Kupić żółte żonkile",
            "baseText": "Zażółć gęślą jaźń — ĄĆĘŁŃÓŚŹŻ",
        }),
    );
    assert_eq!(st.blocks[plain_idx].is_task, Some(true));
    assert_eq!(st.blocks[plain_idx].done, Some(false));
    assert_eq!(st.blocks[plain_idx].text, "Kupić żółte żonkile");

    let st = run_editor_cmd(
        &mut shell,
        json!({
            "type": "updateBlock",
            "blockId": plain_id,
            "text": "Już bez znacznika zadania",
            "baseText": "[ ] Kupić żółte żonkile",
        }),
    );
    assert_eq!(st.blocks[plain_idx].is_task, None);
    assert_eq!(st.blocks[plain_idx].text, "Już bez znacznika zadania");

    // 3. Opening and closing a code fence inside a list item never swallows later blocks.
    let fence_idx = 2_508;
    let fence_id = st.blocks[fence_idx].id.clone();
    let fence_base = st.blocks[fence_idx].text.clone();
    let st = run_editor_cmd(
        &mut shell,
        json!({
            "type": "updateBlock",
            "blockId": fence_id,
            "text": "```rust\nfn żółw() -> i32 { 42 }",
            "baseText": fence_base,
        }),
    );
    assert_eq!(st.blocks.len(), 5_000);
    assert!(
        st.source
            .contains("```rust\n  fn żółw() -> i32 { 42 }\n  ```")
    );

    let st = run_editor_cmd(
        &mut shell,
        json!({
            "type": "updateBlock",
            "blockId": fence_id,
            "text": "```rust\nfn żółw() -> i32 { 42 }\n```",
            "baseText": "```rust\nfn żółw() -> i32 { 42 }",
        }),
    );
    assert_eq!(st.blocks.len(), 5_000);
    assert_eq!(st.blocks[fence_idx].id, fence_id);

    // 4. Paragraph -> Heading -> Blockquote transitions preserve block count & kinds.
    let para_idx = 2_507;
    let para_id = st.blocks[para_idx].id.clone();
    let para_base = st.blocks[para_idx].text.clone();
    let st = run_editor_cmd(
        &mut shell,
        json!({
            "type": "updateBlock",
            "blockId": para_id,
            "text": "### Nagłówek w środku 5000 bloków",
            "baseText": para_base,
        }),
    );
    assert_eq!(st.blocks[para_idx].kind, Some(EditorBlockKind::Heading));

    let st = run_editor_cmd(
        &mut shell,
        json!({
            "type": "updateBlock",
            "blockId": para_id,
            "text": "> Cytat z polskimi znakami ąćęłńóśźż",
            "baseText": "### Nagłówek w środku 5000 bloków",
        }),
    );
    assert_eq!(st.blocks[para_idx].kind, Some(EditorBlockKind::Quote));
    assert_eq!(st.blocks.len(), 5_000);

    // 5. External conflict fork (`baseText` differs from on-disk block -> `draft_kept_as`).
    let conflict_idx = 3_005;
    let conflict_id = st.blocks[conflict_idx].id.clone();
    let old_base = st.blocks[conflict_idx].text.clone();
    let current_disk = String::from_utf8(fs.file("/vault/Duza.md").unwrap()).unwrap();
    let externally_changed = current_disk.replacen(
        &old_base,
        "Zmienione z zewnątrz przez inny program ąćęłńóśźż",
        1,
    );
    assert_ne!(current_disk, externally_changed);
    fs.write_file("/vault/Duza.md", externally_changed.as_bytes(), None);

    let st = run_editor_cmd(
        &mut shell,
        json!({
            "type": "updateBlock",
            "blockId": conflict_id,
            "text": "Mój szkic użytkownika ąćęłńóśźż",
            "baseText": old_base,
        }),
    );
    let kept_id = st
        .draft_kept_as
        .clone()
        .expect("external conflict must fork draft into draft_kept_as");
    assert_ne!(kept_id, conflict_id);
    assert_eq!(st.blocks.len(), 5_001);
    assert_eq!(
        st.blocks[conflict_idx].text,
        "Zmienione z zewnątrz przez inny program ąćęłńóśźż"
    );
    assert_eq!(st.blocks[conflict_idx + 1].id, kept_id);
    assert_eq!(
        st.blocks[conflict_idx + 1].text,
        "Mój szkic użytkownika ąćęłńóśźż"
    );

    // 6. Undo / Redo round-trip restores exact count, text, and UIDs.
    let after_conflict_source = st.source.clone();
    let undone = run_editor_cmd(&mut shell, json!({ "type": "undo" }));
    assert_eq!(undone.blocks.len(), 5_000);
    assert_eq!(
        undone.blocks[conflict_idx].text,
        "Zmienione z zewnątrz przez inny program ąćęłńóśźż"
    );
    assert_eq!(undone.source, externally_changed);

    let redone = run_editor_cmd(&mut shell, json!({ "type": "redo" }));
    assert_eq!(redone.blocks.len(), 5_001);
    assert_eq!(redone.blocks[conflict_idx + 1].id, kept_id);
    assert_eq!(redone.source, after_conflict_source);
}
