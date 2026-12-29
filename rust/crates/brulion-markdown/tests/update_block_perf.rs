//! Performance and correctness regression tests for single-block edits (`set_body`,
//! `set_body_over`, `index_of_uid`) on large (5,000-block) `BlockDocument`s.

use std::time::Instant;

use brulion_markdown::{BlockDocument, BlockKind};

fn build_large_markdown(block_count: usize) -> String {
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

#[test]
fn set_body_across_different_blocks_in_5000_block_document_is_fast_and_exact() {
    let source = build_large_markdown(5_000);
    let mut fast = BlockDocument::new(&source);
    assert_eq!(fast.count(), 5_000);

    // 20 single-block edits across 20 distinct blocks throughout the 5,000-block document.
    // Without the first-edit fast path each edit runs full-document normalisation (~20 ms each,
    // >400 ms total in debug builds); with incremental fast paths all 20 edits take a few ms.
    let targets: Vec<usize> = (0..20).map(|k| 100 + k * 240).collect();
    let t0 = Instant::now();
    for &idx in &targets {
        let updated = format!("{} — edycja ąćęłńóśźż", fast.at(idx).body);
        let res = fast.set_body(idx, &updated);
        assert!(res.changed());
        assert_eq!(res.changes.len(), 1);
        assert_eq!(res.changes[0].first, idx);
        assert_eq!(res.changes[0].count, 1);
    }
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    eprintln!("BlockDocument::set_body x20 distinct blocks (5000 blocks): {elapsed_ms:.2}ms");

    // Verify exact parity with a fresh parse of the serialized document.
    let reread = BlockDocument::new(&fast.text());
    assert_eq!(reread.count(), fast.count());
    assert_eq!(reread.text(), fast.text());
    for &idx in &targets {
        assert_eq!(reread.at(idx).kind, fast.at(idx).kind);
        assert_eq!(reread.at(idx).body, fast.at(idx).body);
        assert_eq!(reread.at(idx).line, fast.at(idx).line);
    }

    assert!(
        elapsed_ms < 80.0,
        "20 distinct-block set_body calls on 5,000 blocks took {elapsed_ms:.2}ms (budget: <80ms)"
    );
}

#[test]
fn set_body_over_across_different_blocks_in_5000_block_document_is_fast_and_exact() {
    let source = build_large_markdown(5_000);
    let mut doc = BlockDocument::new(&source);
    assert_eq!(doc.count(), 5_000);

    let targets: Vec<usize> = (0..20).map(|k| 150 + k * 240).collect();
    let t0 = Instant::now();
    for &idx in &targets {
        let over = doc.block_source(idx).to_owned();
        let updated = format!("{} — set_body_over ąćęłńóśźż", doc.at(idx).body);
        let res = doc.set_body_over(idx, &over, &updated);
        assert!(res.changed());
    }
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    eprintln!("BlockDocument::set_body_over x20 distinct blocks (5000 blocks): {elapsed_ms:.2}ms");

    let reread = BlockDocument::new(&doc.text());
    assert_eq!(reread.text(), doc.text());
    assert_eq!(reread.count(), doc.count());

    assert!(
        elapsed_ms < 80.0,
        "20 distinct-block set_body_over calls on 5,000 blocks took {elapsed_ms:.2}ms (budget: <80ms)"
    );
}

#[test]
fn single_block_structural_transitions_in_5000_block_document_stay_exact() {
    let source = build_large_markdown(5_000);
    let mut fast = BlockDocument::new(&source);
    let mut slow = fast.clone();
    slow.set_typing_shortcut(false);

    // 1. Plain list item -> unclosed code fence (must close fence so following blocks are not eaten)
    let list_idx = 2_505;
    assert_eq!(fast.at(list_idx).kind, BlockKind::ListItem);
    let a = fast.set_body(list_idx, "```rust\nlet x = 1;");
    let b = slow.set_body(list_idx, "```rust\nlet x = 1;");
    assert_eq!(a, b);
    assert_eq!(fast.text(), slow.text());
    assert_eq!(BlockDocument::new(&fast.text()).count(), fast.count());

    // 2. Close the code fence explicitly
    let a = fast.set_body(list_idx, "```rust\nlet x = 1;\n```");
    let b = slow.set_body(list_idx, "```rust\nlet x = 1;\n```");
    assert_eq!(a, b);
    assert_eq!(fast.text(), slow.text());
    assert_eq!(BlockDocument::new(&fast.text()).count(), fast.count());

    // 3. Paragraph -> heading -> blockquote -> list item -> paragraph
    let para_idx = 2_507;
    assert_eq!(fast.at(para_idx).kind, BlockKind::Paragraph);
    for body in [
        "### Nowy nagłówek ąćęłńóśźż",
        "> Cytat wieloliniowy\n> druga linia żółwia",
        "- Zamieniony na punkt listy",
        "Zwykły akapit po powrocie",
    ] {
        let a = fast.set_body(para_idx, body);
        let b = slow.set_body(para_idx, body);
        assert_eq!(a, b, "transition mismatch for {body:?}");
        assert_eq!(fast.text(), slow.text(), "text mismatch for {body:?}");
        assert_eq!(
            fast.at(para_idx).kind,
            slow.at(para_idx).kind,
            "kind mismatch for {body:?}"
        );
    }

    // 4. Open display math `$$` in a list item followed by `$$` in a later item
    let math_idx = 2_510;
    let a = fast.set_body(math_idx, "$$");
    let b = slow.set_body(math_idx, "$$");
    assert_eq!(a, b);
    assert_eq!(fast.text(), slow.text());
    let a = fast.set_body(math_idx + 1, "x\n$$");
    let b = slow.set_body(math_idx + 1, "x\n$$");
    assert_eq!(a, b);
    assert_eq!(fast.text(), slow.text());
    assert_eq!(BlockDocument::new(&fast.text()).count(), fast.count());
}

#[test]
fn uid_index_and_inline_cache_stay_exact_across_mutations_and_undo() {
    let source = build_large_markdown(5_000);
    let mut doc = BlockDocument::new(&source);
    assert_eq!(doc.count(), 5_000);

    // 1. O(1) UID index agrees with linear scan for all 5,000 blocks.
    let t_uid = Instant::now();
    for i in 0..doc.count() {
        let uid = doc.at(i).uid;
        assert_eq!(doc.index_of_uid(uid), Some(i));
    }
    let uid_ms = t_uid.elapsed().as_secs_f64() * 1000.0;
    assert!(
        uid_ms < 50.0,
        "5,000 index_of_uid lookups took {uid_ms:.2}ms (expected O(1) lookup)"
    );

    // 2. Cached inline tags/links match extract_inline and invalidate on edit.
    let idx = 2_500;
    let (tags, links) = doc.block_inline_tags_and_links(idx);
    assert_eq!(tags, &["praca".to_string()]);
    assert_eq!(links, &["Projekty/Dom".to_string()]);

    let v0 = doc.version();
    doc.set_body(idx, "[ ] Zmienione [[Zażółć gęślą jaźń]] oraz #żółw #nowy");
    let (tags2, links2) = doc.block_inline_tags_and_links(idx);
    assert_eq!(tags2, &["żółw".to_string(), "nowy".to_string()]);
    assert_eq!(links2, &["Zażółć gęślą jaźń".to_string()]);

    // 3. Structural edits (insert, move, remove, undo/redo) keep uid_index and inline cache exact.
    let delta = doc.diff_from(&v0);
    let inserted = doc.insert_after(Some(idx), "Nowy [[Link]] #etykieta", 0, true);
    let new_idx = inserted.focus.unwrap();
    let new_uid = doc.at(new_idx).uid;
    assert_eq!(doc.index_of_uid(new_uid), Some(new_idx));
    assert_eq!(
        doc.block_inline_tags_and_links(new_idx),
        (&["etykieta".to_string()][..], &["Link".to_string()][..])
    );

    doc.move_up(new_idx);
    let moved_idx = doc.index_of_uid(new_uid).unwrap();
    assert_eq!(doc.at(moved_idx).uid, new_uid);

    doc.remove(moved_idx, false);
    assert_eq!(doc.index_of_uid(new_uid), None);
    assert_eq!(doc.count(), 5_000);

    // Revert the earlier set_body edit and confirm cached inline summary restores too.
    assert!(doc.revert(&delta).is_some());
    let (tags_reverted, links_reverted) = doc.block_inline_tags_and_links(idx);
    assert_eq!(tags_reverted, &["praca".to_string()]);
    assert_eq!(links_reverted, &["Projekty/Dom".to_string()]);

    // Reapply and verify again.
    assert!(doc.reapply(&delta).is_some());
    let (tags_reapplied, links_reapplied) = doc.block_inline_tags_and_links(idx);
    assert_eq!(tags_reapplied, &["żółw".to_string(), "nowy".to_string()]);
    assert_eq!(links_reapplied, &["Zażółć gęślą jaźń".to_string()]);
}

#[test]
fn fence_and_comment_minimal_regressions_match_long_way_and_reparse() {
    // 1. New child inserted under an item with an unclosed backtick fence must trigger closing
    //    the fence (previously `insert_after` left `has_text = false` on the new item).
    let mut doc = BlockDocument::new("- Żółw 0\n- Żółw 1\n  ```\n  kod 1\n");
    doc.insert_after(Some(1), "dziecko", 1, true);
    assert!(
        doc.text().contains("  kod 1\n  ```\n"),
        "expected closing backtick fence before new child, got:\n{}",
        doc.text()
    );
    let reparsed = BlockDocument::new(&doc.text());
    assert_eq!(reparsed.count(), doc.count());
    for i in 0..doc.count() {
        assert_eq!(reparsed.at(i).line, doc.at(i).line, "line mismatch at {i}");
        assert_eq!(
            reparsed.at(i).parent,
            doc.at(i).parent,
            "parent mismatch at {i}"
        );
    }

    // 2. New child under an item with an unclosed tilde fence after frontmatter.
    let tilde = "---\ntytuł: Łódź\n---\n- Żółw 0\n- Żółw 1\n- Żółw 2\n  ~~~~ py\n  if ż 2:\n- Żółw 3\n- Żółw 4\n- Żółw 5";
    let mut doc = BlockDocument::new(tilde);
    doc.insert_after(Some(3), "nowy", 1, true);
    let reparsed = BlockDocument::new(&doc.text());
    assert_eq!(reparsed.count(), doc.count());
    for i in 0..doc.count() {
        assert_eq!(reparsed.at(i).line, doc.at(i).line, "tilde line at {i}");
        assert_eq!(
            reparsed.at(i).parent,
            doc.at(i).parent,
            "tilde parent at {i}"
        );
    }

    // 3. Multi-line insert_after (both closed top-level code block and unclosed fence inside a
    //    list item) & split keep `own_line_breaks` accurate so subsequent block line numbers match
    //    a fresh parse and delta revert/reapply round-trip.
    let mut doc = BlockDocument::new("- pierwszy\n- drugi\n- trzeci\n");
    let v0 = doc.version();
    doc.insert_after(Some(0), "```js\nlet a = 1;\n```", 0, false);
    doc.insert_after(Some(0), "```js\nlet b = 2;", 0, true);
    let reparsed = BlockDocument::new(&doc.text());
    assert_eq!(reparsed.count(), doc.count());
    for i in 0..doc.count() {
        assert_eq!(
            reparsed.at(i).line,
            doc.at(i).line,
            "multi-line insert line mismatch at {i}"
        );
    }
    doc.split(0, 4, false);
    let delta = doc.diff_from(&v0);
    let mut replay = doc.clone();
    assert!(replay.revert(&delta).is_some());
    assert!(replay.reapply(&delta).is_some());
    assert_eq!(replay.text(), doc.text());
    for i in 0..doc.count() {
        assert_eq!(replay.at(i).line, doc.at(i).line, "replay line at {i}");
    }

    // 4. First `set_body` on a freshly loaded document with fences and comments must match the
    //    long way (`set_typing_shortcut(false)`).
    for sample in [
        "- | a | b |\n|---|---|\n- \n# ```calc\n- ",
        "- Kot\n%% ąę %% ```\n%% ąę\n- ```\n- ```\n- %% ąę %%\n",
    ] {
        for row in 0..BlockDocument::new(sample).count() {
            for suffix in ["ą", "\n```", "\n%% ąę %%"] {
                let mut fast = BlockDocument::new(sample);
                let mut slow = fast.clone();
                slow.set_typing_shortcut(false);
                let next_body = format!("{}{suffix}", fast.at(row).body);
                let a = fast.set_body(row, &next_body);
                let b = slow.set_body(row, &next_body);
                assert_eq!(
                    a, b,
                    "EditResult mismatch for {sample:?} row={row} suffix={suffix:?}"
                );
                assert_eq!(
                    fast.text(),
                    slow.text(),
                    "text mismatch for {sample:?} row={row} suffix={suffix:?}"
                );
            }
        }
    }
}
