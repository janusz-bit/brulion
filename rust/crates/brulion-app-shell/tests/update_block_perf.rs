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

fn measure_e2e_updates(block_count: usize) -> (f64, Vec<f64>) {
    let source = build_large_note(block_count);
    let (mut shell, _fs) = make_large_shell(&source);

    let t_open = Instant::now();
    let open: EditorStateResult = serde_json::from_value(
        shell
            .handle_rpc("editor.open", json!({ "pageId": "Duza.md" }))
            .unwrap(),
    )
    .unwrap();
    let open_ms = t_open.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(open.blocks.len(), block_count);

    let mid = block_count / 2;
    let target = &open.blocks[mid];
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
    assert_eq!(res1.blocks.len(), block_count);
    assert_eq!(res1.blocks[mid].id, target_id);
    assert_eq!(res1.changes.len(), 1);
    assert_eq!(res1.changes[0].block_id, target_id);

    let base2 = res1.blocks[mid].text.clone();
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

    let tail = block_count - 5;
    let other = &open.blocks[tail];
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

    (open_ms, vec![update1_ms, update2_ms, update3_ms])
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

#[test]
fn update_block_in_5000_block_note_is_fast_end_to_end() {
    // Measure both 500 blocks and 5,000 blocks (10x size) so we verify O(N) linear scaling
    // independent of CI runner CPU speed: before the fix `to_editor_blocks` had O(N^2) loops
    // causing 5,000-block updates to scale ~80-100x slower than 500-block updates and exceed
    // `editor.open` latency by >2x.
    let (open_500_ms, updates_500) = measure_e2e_updates(500);
    let (open_5000_ms, updates_5000) = measure_e2e_updates(5_000);

    let med_500 = median(updates_500.clone());
    let med_5000 = median(updates_5000.clone());
    let scaling_ratio = med_5000 / med_500.max(0.5);

    eprintln!(
        "E2E 500 blocks: open={open_500_ms:.2}ms, updates={updates_500:.2?} (median={med_500:.2}ms)"
    );
    eprintln!(
        "E2E 5000 blocks: open={open_5000_ms:.2}ms, updates={updates_5000:.2?} (median={med_5000:.2}ms), 10x scaling={scaling_ratio:.2}x"
    );

    // 1. 10x larger note must scale roughly linearly (<=25x), never quadratically (~80-100x).
    assert!(
        scaling_ratio < 25.0,
        "E2E updateBlock scaled super-linearly from 500 to 5,000 blocks: 500_med={med_500:.2}ms, 5000_med={med_5000:.2}ms (ratio={scaling_ratio:.2}x, budget <25x)"
    );
    // 2. A single-block update on 5,000 blocks must stay faster than opening the note (since
    //    `BlockDocument::set_body` is O(1) and `to_editor_blocks` reuses cached inline metadata).
    assert!(
        med_5000 < open_5000_ms,
        "E2E updateBlock median ({med_5000:.2}ms) was slower than full editor.open ({open_5000_ms:.2}ms)"
    );
    // 3. Generous absolute ceiling that still catches multi-second O(N^2) regressions without
    //    flaking on noisy 2-core debug CI runners (where VaultIndex re-parse + JSON round-trip
    //    dominate at ~300-450ms in unoptimized debug builds).
    assert!(
        med_5000 < 1_500.0,
        "E2E updateBlock median on 5,000 blocks too slow: {med_5000:.2}ms (budget: <1500ms in debug)"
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
