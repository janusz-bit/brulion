use brulion_app_ui::diff::{
    ConflictHunk, DEFAULT_MAX_COST, DiffHelper, DiffKind, DiffOp, DiffRowKind, HunkChoice,
    WordSegment, diff_lines, diff_sequences, segments_html,
};

fn unified_kinds(rows: &[brulion_app_ui::diff::UnifiedRow]) -> String {
    rows.iter()
        .map(|r| r.kind.as_str().chars().next().unwrap())
        .collect()
}

fn split_kinds(rows: &[brulion_app_ui::diff::SplitRow]) -> String {
    rows.iter()
        .map(|r| r.kind.as_str().chars().next().unwrap())
        .collect()
}

fn view_kinds(rows: &[brulion_app_ui::diff::ViewRow]) -> String {
    rows.iter()
        .map(|r| r.kind.as_str().chars().next().unwrap())
        .collect()
}

fn hunk_kinds(hunks: &[ConflictHunk]) -> String {
    hunks
        .iter()
        .map(|h| h.kind_str().chars().next().unwrap())
        .collect()
}

fn script_transforms(a: &[i32], b: &[i32], ops: &[DiffOp]) -> bool {
    let mut out = Vec::new();
    let mut ai = 0;
    let mut bi = 0;
    for &op in ops {
        match op.kind {
            DiffKind::Equal => {
                if op.old_index != Some(ai) || op.new_index != Some(bi) || a.get(ai) != b.get(bi) {
                    return false;
                }
                out.push(a[ai]);
                ai += 1;
                bi += 1;
            }
            DiffKind::Delete => {
                if op.old_index != Some(ai) {
                    return false;
                }
                ai += 1;
            }
            DiffKind::Insert => {
                if op.new_index != Some(bi) {
                    return false;
                }
                out.push(b[bi]);
                bi += 1;
            }
        }
    }
    ai == a.len() && bi == b.len() && out == b
}

fn edit_cost(ops: &[DiffOp]) -> usize {
    ops.iter().filter(|op| op.kind != DiffKind::Equal).count()
}

#[test]
fn diff_sequences_minimal() {
    let rows: &[(&[i32], &[i32], usize)] = &[
        (&[1, 2, 3], &[1, 2, 3], 0),
        (&[], &[], 0),
        (&[], &[1, 2], 2),
        (&[1, 2], &[], 2),
        (&[1, 2, 3], &[1, 4, 3], 2),
        (&[1, 2, 3, 1, 2, 2, 1], &[3, 2, 1, 2, 1, 3], 5),
        (&[2, 3], &[1, 2, 3], 1),
        (&[1, 2, 3], &[1, 2], 1),
        (&[1, 2], &[2, 1], 2),
    ];
    for &(a, b, cost) in rows {
        let ops = diff_sequences(a, b, DEFAULT_MAX_COST);
        assert!(script_transforms(a, b, &ops));
        assert_eq!(edit_cost(&ops), cost);
    }
}

#[test]
fn diff_sequences_random_round_trip() {
    let mut seed: u32 = 12345;
    let mut next = || {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        ((seed >> 16) % 6) as i32
    };
    for round in 0..200 {
        let na = (next() * 3) as usize;
        let nb = (next() * 3) as usize;
        let a: Vec<i32> = (0..na).map(|_| next()).collect();
        let b: Vec<i32> = (0..nb).map(|_| next()).collect();
        let ops = diff_sequences(&a, &b, DEFAULT_MAX_COST);
        assert!(script_transforms(&a, &b, &ops), "round {round}");
    }
}

#[test]
fn diff_sequences_cost_limit() {
    let a: Vec<i32> = (0..300).collect();
    let b: Vec<i32> = (1000..1300).collect();
    let ops = diff_sequences(&a, &b, 10);
    assert!(script_transforms(&a, &b, &ops));
    assert_eq!(edit_cost(&ops), 600);
}

#[test]
fn deletions_before_insertions() {
    let ops = diff_lines("a\nx\ny\nb\n", "a\nX\nY\nb\n");
    let k: String = ops
        .iter()
        .map(|op| match op.kind {
            DiffKind::Equal => '=',
            DiffKind::Delete => '-',
            DiffKind::Insert => '+',
        })
        .collect();
    assert_eq!(k, "=--++=");
}

#[test]
fn unified_rows_detail() {
    let h = DiffHelper::new();
    let rows = h.unified_rows("Ala ma kota\nżółw\n", "Ala ma psa\nżółw\nnowy\n", -1);
    assert_eq!(unified_kinds(&rows), "diei");
    let del = &rows[0];
    assert_eq!(del.old_no, 1);
    assert_eq!(del.new_no, 0);
    assert_eq!(del.segments.len(), 2);
    assert_eq!(del.segments[0].text, "Ala ma ");
    assert!(!del.segments[0].changed);
    assert_eq!(del.segments[1].text, "kota");
    assert!(del.segments[1].changed);
    let ins = &rows[3];
    assert_eq!(ins.new_no, 3);
    assert!(ins.segments.is_empty());
}

#[test]
fn line_endings_ignored() {
    let h = DiffHelper::new();
    let s = h.stats("a\r\nb\r\n", "a\nb");
    assert_eq!(s.added, 0);
    assert_eq!(s.removed, 0);
    assert_eq!(s.unchanged, 2);
    assert_eq!(h.stats("", "").unchanged, 0);
}

#[test]
fn split_rows_pairs() {
    let h = DiffHelper::new();
    let rows = h.split_rows("a\nb\nc\n", "a\nB\nX\nc\n", -1);
    assert_eq!(split_kinds(&rows), "ecie");
    assert_eq!(rows[1].left, "b");
    assert_eq!(rows[1].right, "B");
    assert_eq!(rows[2].left, "");
    assert_eq!(rows[2].old_no, 0);
    assert_eq!(rows[2].new_no, 3);
}

#[test]
fn context_collapse() {
    let h = DiffHelper::new();
    let mut a = String::new();
    for i in 1..=20 {
        a.push_str(&format!("wiersz {i}\n"));
    }
    let b = a.replace("wiersz 10\n", "wiersz dziesiąty\n");
    let rows = h.unified_rows(&a, &b, 2);
    assert_eq!(unified_kinds(&rows), "seediees");
    assert_eq!(rows.first().unwrap().count, 7);
    assert_eq!(rows.last().unwrap().count, 8);
    assert_eq!(rows.first().unwrap().old_start, 1);

    let small = h.unified_rows("a\nb\nc\nd\n", "a\nb\nc\nX\n", 2);
    assert_eq!(unified_kinds(&small), "eeedi");
    assert_eq!(unified_kinds(&h.unified_rows(&a, &a, 3)), "s");
}

#[test]
fn word_segments_skip_rewrites() {
    let h = DiffHelper::new();
    let rows = h.split_rows("Zupełnie inny tekst\n", "Nic wspólnego tutaj\n", -1);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].left_segments.is_empty());
}

#[test]
fn segments_html_escapes() {
    let segs = [
        WordSegment {
            text: "  a<b".into(),
            changed: false,
        },
        WordSegment {
            text: "ż&".into(),
            changed: true,
        },
    ];
    assert_eq!(
        segments_html(&segs, "#123456"),
        "<span style=\"white-space:pre-wrap\">  a&lt;b<span style=\"background-color:#123456\">ż&amp;</span></span>"
    );
}

#[test]
fn conflict_hunks_round_trip() {
    let h = DiffHelper::new();
    let ours = "# Zakupy\r\n- mleko\r\n- chleb\r\n- masło\r\n";
    let theirs = "# Zakupy\n- mleko\n- bułki\n- masło\n- ser\n";
    let hunks = h.conflict_hunks(ours, theirs);
    assert_eq!(hunk_kinds(&hunks), "scsc");
    assert_eq!(
        hunks[1],
        ConflictHunk::Conflict {
            ours: "- chleb\r\n".into(),
            theirs: "- bułki\n".into(),
            ours_line: 3,
            theirs_line: 3,
        }
    );
    assert_eq!(
        hunks[3],
        ConflictHunk::Conflict {
            ours: String::new(),
            theirs: "- ser\n".into(),
            ours_line: 0,
            theirs_line: 5,
        }
    );

    assert_eq!(h.resolve_hunks(&hunks, &[]), ours);
    assert_eq!(
        h.resolve_hunks(&hunks, &[HunkChoice::ours(), HunkChoice::ours()]),
        ours
    );
    assert_eq!(
        h.resolve_hunks(&hunks, &[HunkChoice::theirs(), HunkChoice::both()]),
        "# Zakupy\r\n- mleko\r\n- bułki\n- masło\r\n- ser\n"
    );
    assert_eq!(
        h.resolve_hunks(
            &hunks,
            &[HunkChoice::manual("- chleb i bułki"), HunkChoice::ours()]
        ),
        "# Zakupy\r\n- mleko\r\n- chleb i bułki\r\n- masło\r\n"
    );
}

#[test]
fn conflict_hunks_manual_keeps_line_endings() {
    let h = DiffHelper::new();
    let ours = "Zadania\r\n- zadzwonić do mamy\r\n- kupić żółty ser\r\nKoniec\r\n";
    let theirs = "Zadania\r\n- napisać do taty\r\nKoniec\r\n";
    let hunks = h.conflict_hunks(ours, theirs);
    assert_eq!(hunk_kinds(&hunks), "scs");
    assert_eq!(
        h.resolve_hunks(
            &hunks,
            &[HunkChoice::manual(
                "- zadzwonić do mamy\n- napisać do taty\n"
            )]
        ),
        "Zadania\r\n- zadzwonić do mamy\r\n- napisać do taty\r\nKoniec\r\n"
    );

    let lf_hunks = h.conflict_hunks("a\nb\n", "a\nc\n");
    assert_eq!(
        h.resolve_hunks(&lf_hunks, &[HunkChoice::manual("b\r\nc\r\n")]),
        "a\nb\nc\n"
    );
}

#[test]
fn diff_cache_follows_inputs() {
    let h = DiffHelper::new();
    let base = "jeden\ndwa\ntrzy\n";
    assert_eq!(h.stats(base, base).added, 0);
    assert_eq!(h.stats(base, &format!("{base}cztery\n")).added, 1);
    assert_eq!(
        unified_kinds(&h.unified_rows(base, &format!("{base}cztery\n"), -1)),
        "eeei"
    );
    assert_eq!(h.stats(base, "jeden\n").removed, 2);
    assert_eq!(split_kinds(&h.split_rows(base, base, -1)), "eee");
    assert_eq!(
        hunk_kinds(&h.conflict_hunks(base, "jeden\nDWA\ntrzy\n")),
        "scs"
    );
    assert_eq!(h.stats(base, base).unchanged, 3);
}

#[test]
fn conflict_hunks_both_joins_last_lines() {
    let h = DiffHelper::new();
    let hunks = h.conflict_hunks("a\nmoje", "a\nich");
    assert_eq!(hunk_kinds(&hunks), "sc");
    assert_eq!(
        h.resolve_hunks(&hunks, &[HunkChoice::both()]),
        "a\nmoje\nich"
    );
}

#[test]
fn conflict_hunks_identical() {
    let h = DiffHelper::new();
    let hunks = h.conflict_hunks("x\ny\n", "x\ny\n");
    assert_eq!(hunk_kinds(&hunks), "s");
    assert_eq!(
        hunks[0],
        ConflictHunk::Same {
            text: "x\ny\n".into(),
            lines: 2
        }
    );
    assert!(h.conflict_hunks("", "").is_empty());
}

#[test]
fn view_rows_have_every_key() {
    let h = DiffHelper::new();
    let a = "jeden\ndwa\ntrzy\ncztery\npięć\nsześć\nsiedem\nosiem\n";
    let b = "jeden\nDWA\ntrzy\ncztery\npięć\nsześć\nsiedem\nosiem\ndziewięć\n";
    for split in [false, true] {
        let rows = h.view_rows(a, b, split, 1);
        assert!(view_kinds(&rows).contains('s'));
        if split {
            let plain = h.split_rows(a, b, 1);
            assert_eq!(rows.len(), plain.len());
            for (r, p) in rows.iter().zip(&plain) {
                assert_eq!(r.kind, p.kind);
                assert_eq!(r.old_no, p.old_no);
                assert_eq!(r.new_no, p.new_no);
                assert_eq!(r.count, p.count);
                assert_eq!(r.left_text, p.left);
                assert_eq!(r.right_text, p.right);
                assert_eq!(r.left_segments, p.left_segments);
                assert_eq!(r.right_segments, p.right_segments);
            }
        } else {
            let plain = h.unified_rows(a, b, 1);
            assert_eq!(rows.len(), plain.len());
            for (r, p) in rows.iter().zip(&plain) {
                assert_eq!(r.kind, p.kind);
                assert_eq!(r.old_no, p.old_no);
                assert_eq!(r.new_no, p.new_no);
                assert_eq!(r.count, p.count);
                assert_eq!(r.text, p.text);
                assert_eq!(r.segments, p.segments);
                assert_eq!(r.kind == DiffRowKind::Skip, r.count > 0);
            }
        }
    }
}

#[test]
fn conflict_indexes_and_resolve_with() {
    let h = DiffHelper::new();
    let ours = "a\nzażółć\nc\nd\nłódź\n";
    let theirs = "a\ngęślą\nc\nd\njaźń\n";
    let hunks = h.conflict_hunks(ours, theirs);
    let indexes = h.conflict_indexes(&hunks);
    assert_eq!(indexes.len(), 2);
    for &i in &indexes {
        assert!(hunks[i].is_conflict());
    }
    assert!(h.conflict_indexes(&[]).is_empty());

    let choices = [HunkChoice::ours(), HunkChoice::manual("ręcznie")];
    assert_eq!(
        h.resolve_hunks_with(
            &hunks,
            &[String::new(), "manual".into()],
            &["ignored".into(), "ręcznie".into()]
        ),
        h.resolve_hunks(&hunks, &choices)
    );
    assert_eq!(
        h.resolve_hunks_with(&hunks, &["theirs".into(), "theirs".into()], &[]),
        theirs
    );
    assert_eq!(h.resolve_hunks_with(&hunks, &[], &[]), ours);
}
