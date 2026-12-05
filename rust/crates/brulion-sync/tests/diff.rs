//! tst_sync_diff: line diff (Myers with budget) and diff3 regions.

#![allow(clippy::useless_vec)]

mod common;

use brulion_sync::*;
use common::Mt19937;

fn hunk(a_start: usize, a_length: usize, b_start: usize, b_length: usize) -> DiffHunk {
    DiffHunk {
        a_start,
        a_length,
        b_start,
        b_length,
    }
}

fn diff(a: &[String], b: &[String]) -> Vec<DiffHunk> {
    diff_lines(a, b, DIFF_BUDGET)
}

const ALPHABET: [&str; 6] = ["", "- a", "- b", "# H", "ąę", "żółw"];

fn random_lines(r: &mut Mt19937, n: usize) -> Vec<String> {
    (0..n)
        .map(|_| ALPHABET[r.below(ALPHABET.len())].to_owned())
        .collect()
}

/// Matched index pairs implied by hunks (lines between hunks are equal).
fn matches_of(hunks: &[DiffHunk], a_length: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let (mut pa, mut pb) = (0, 0);
    let mut all = hunks.to_vec();
    all.push(hunk(a_length, 0, 0, 0));
    for h in &all {
        while pa < h.a_start {
            out.push((pa, pb));
            pa += 1;
            pb += 1;
        }
        pa = h.a_start + h.a_length;
        pb = h.b_start + h.b_length;
    }
    out
}

fn lcs_length(a: &[String], b: &[String]) -> usize {
    let mut dp = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    dp[0][0]
}

fn ok(lines: Vec<String>) -> Diff3Region {
    Diff3Region {
        ok: lines,
        ..Diff3Region::default()
    }
}

fn conflict(a: Vec<String>, o: Vec<String>, b: Vec<String>) -> Diff3Region {
    Diff3Region {
        conflict: true,
        a,
        o,
        b,
        ok: Vec::new(),
    }
}

/// A version of `base` with some lines deleted, changed and inserted.
fn derive(r: &mut Mt19937, base: &[String], tag: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, line) in base.iter().enumerate() {
        let p = r.below(100);
        if p >= 10 {
            out.push(if p < 20 {
                format!("{tag}-zmiana-{i}")
            } else {
                line.clone()
            });
        }
        if r.chance(10) {
            out.push(format!("{tag}-nowa-{i}"));
        }
    }
    if r.chance(30) {
        out.insert(0, format!("{tag}-na-początku"));
    }
    out
}

fn merged_lines(regions: &[Diff3Region]) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    let mut clean = true;
    for region in regions {
        if region.conflict {
            clean = false;
            out.extend_from_slice(&region.a);
        } else {
            out.extend_from_slice(&region.ok);
        }
    }
    (out, clean)
}

fn slice(list: &[String], start: isize, end: isize) -> Vec<String> {
    if end > start {
        let s = start.clamp(0, list.len() as isize) as usize;
        let e = end.clamp(0, list.len() as isize) as usize;
        list[s..e.max(s)].to_vec()
    } else {
        Vec::new()
    }
}

/// node-diff3's diff3Merge (excludeFalseConflicts) as written there — regions bounded per side
/// by min/max over that side's hunks — on top of diff_lines(). A reference for diff3_regions().
fn reference_diff3(a: &[String], o: &[String], b: &[String]) -> Vec<Diff3Region> {
    struct Hunk {
        from_a: bool,
        o_start: isize,
        o_length: isize,
        ab_start: isize,
        ab_length: isize,
    }
    let mut hunks: Vec<Hunk> = Vec::new();
    for (from_a, side) in [(true, a), (false, b)] {
        for h in diff(o, side) {
            hunks.push(Hunk {
                from_a,
                o_start: h.a_start as isize,
                o_length: h.a_length as isize,
                ab_start: h.b_start as isize,
                ab_length: h.b_length as isize,
            });
        }
    }
    hunks.sort_by_key(|h| h.o_start);
    let mut results = Vec::new();
    let mut ok_buffer: Vec<String> = Vec::new();
    let mut current = 0isize;
    let mut i = 0;
    while i < hunks.len() {
        let first = &hunks[i];
        let region_start = first.o_start;
        let mut region_end = first.o_start + first.o_length;
        if region_start > current {
            ok_buffer.extend(slice(o, current, region_start));
        }
        let mut j = i + 1;
        while j < hunks.len() && hunks[j].o_start <= region_end {
            region_end = region_end.max(hunks[j].o_start + hunks[j].o_length);
            j += 1;
        }
        if j - i == 1 {
            if first.ab_length > 0 {
                let src = if first.from_a { a } else { b };
                ok_buffer.extend(slice(src, first.ab_start, first.ab_start + first.ab_length));
            }
        } else {
            let mut bounds = [
                [a.len() as isize, -1, o.len() as isize, -1],
                [b.len() as isize, -1, o.len() as isize, -1],
            ];
            for h in &hunks[i..j] {
                let bd = &mut bounds[if h.from_a { 0 } else { 1 }];
                bd[0] = bd[0].min(h.ab_start);
                bd[1] = bd[1].max(h.ab_start + h.ab_length);
                bd[2] = bd[2].min(h.o_start);
                bd[3] = bd[3].max(h.o_start + h.o_length);
            }
            let a_content = slice(
                a,
                bounds[0][0] + (region_start - bounds[0][2]),
                bounds[0][1] + (region_end - bounds[0][3]),
            );
            let b_content = slice(
                b,
                bounds[1][0] + (region_start - bounds[1][2]),
                bounds[1][1] + (region_end - bounds[1][3]),
            );
            if a_content == b_content {
                ok_buffer.extend(a_content);
            } else {
                if !ok_buffer.is_empty() {
                    results.push(ok(std::mem::take(&mut ok_buffer)));
                }
                results.push(conflict(
                    a_content,
                    slice(o, region_start, region_end),
                    b_content,
                ));
            }
        }
        current = region_end;
        i = j;
    }
    if (o.len() as isize) > current {
        ok_buffer.extend(slice(o, current, o.len() as isize));
    }
    if !ok_buffer.is_empty() {
        results.push(ok(ok_buffer));
    }
    results
}

#[test]
fn mt19937_is_the_standard_one() {
    let mut r = Mt19937::new(5489);
    for _ in 0..9999 {
        r.next_u32();
    }
    assert_eq!(r.next_u32(), 4_123_659_995);
}

#[test]
fn equal_empty_and_disjoint() {
    assert!(diff(&v!["a", "b"], &v!["a", "b"]).is_empty());
    assert!(diff(&v![], &v![]).is_empty());
    assert_eq!(diff(&v!["a"], &v!["b"]), vec![hunk(0, 1, 0, 1)]);
    assert_eq!(diff(&v![], &v!["x", "y"]), vec![hunk(0, 0, 0, 2)]);
    assert_eq!(diff(&v!["x"], &v![]), vec![hunk(0, 1, 0, 0)]);
}

#[test]
fn changes_in_the_middle() {
    assert_eq!(
        diff(&v!["a", "b", "c"], &v!["a", "X", "b", "c"]),
        vec![hunk(1, 0, 1, 1)]
    );
    assert_eq!(
        diff(&v!["a", "b", "c"], &v!["a", "c"]),
        vec![hunk(1, 1, 1, 0)]
    );
    assert_eq!(
        diff(
            &v!["Zażółć", "gęślą", "jaźń"],
            &v!["Zażółć", "GĘŚLĄ", "jaźń"]
        ),
        vec![hunk(1, 1, 1, 1)]
    );
}

#[test]
fn special_strings_are_ordinary_lines() {
    assert_eq!(
        diff(
            &v!["__proto__", "constructor"],
            &v!["__proto__", "x", "constructor"]
        ),
        vec![hunk(1, 0, 1, 1)]
    );
    assert_eq!(
        diff(&v!["\r", ""], &v!["", "\r", ""]),
        vec![hunk(0, 0, 0, 1)]
    );
}

#[test]
fn random_input_gives_a_longest_common_subsequence() {
    let mut r = Mt19937::new(42);
    for _ in 0..300 {
        let n = r.below(40);
        let a = random_lines(&mut r, n);
        let n = r.below(40);
        let b = random_lines(&mut r, n);
        let pairs = matches_of(&diff(&a, &b), a.len());
        for (i, &(x, y)) in pairs.iter().enumerate() {
            assert_eq!(a[x], b[y]);
            if i > 0 {
                assert!(x > pairs[i - 1].0 && y > pairs[i - 1].1);
            }
        }
        assert_eq!(pairs.len(), lcs_length(&a, &b));
    }
}

#[test]
fn exhausted_budget_stays_correct() {
    let mut r = Mt19937::new(7);
    let a = random_lines(&mut r, 300);
    let b = random_lines(&mut r, 300);
    let hunks = diff_lines(&a, &b, 50);
    for (x, y) in matches_of(&hunks, a.len()) {
        assert_eq!(a[x], b[y]);
    }
    let (mut pa, mut pb) = (0, 0);
    for h in &hunks {
        assert!(h.a_start >= pa && h.b_start >= pb);
        assert_eq!(h.a_start - pa, h.b_start - pb);
        pa = h.a_start + h.a_length;
        pb = h.b_start + h.b_length;
    }
    assert_eq!(a.len() - pa, b.len() - pb);
}

#[test]
fn fast_on_long_notes_with_blank_lines() {
    let lines: Vec<String> = (0..8000)
        .map(|i| {
            if i % 2 == 1 {
                String::new()
            } else {
                format!("akapit {}", i % 37)
            }
        })
        .collect();
    let mut changed = lines.clone();
    for i in (100..8000).step_by(400) {
        changed[i] = format!("zmiana {i}");
    }
    changed.insert(0, "nowy początek".to_owned());
    changed.push("koniec".to_owned());
    let start = std::time::Instant::now();
    let hunks = diff(&lines, &changed);
    assert!(start.elapsed().as_millis() < 20_000);
    assert_eq!(hunks.len(), 22);
}

#[test]
fn bounded_time_for_completely_different_inputs() {
    let a: Vec<String> = (0..20000).map(|i| format!("a{}", i % 97)).collect();
    let b: Vec<String> = (0..20000).map(|i| format!("b{}", i % 89)).collect();
    let start = std::time::Instant::now();
    assert_eq!(diff(&a, &b), vec![hunk(0, 20000, 0, 20000)]);
    assert!(start.elapsed().as_millis() < 50_000);
}

#[test]
fn diff_comm_parts() {
    let parts = diff_comm(&v!["a", "b", "c"], &v!["a", "x", "c", "d"], DIFF_BUDGET);
    let common = |l: &str| CommPart {
        common: true,
        common_lines: v![l],
        ..CommPart::default()
    };
    let changed = |a: Vec<String>, b: Vec<String>| CommPart {
        a,
        b,
        ..CommPart::default()
    };
    assert_eq!(
        parts,
        vec![
            common("a"),
            changed(v!["b"], v!["x"]),
            common("c"),
            changed(v![], v!["d"])
        ]
    );
    assert!(diff_comm(&v![], &v![], DIFF_BUDGET).is_empty());
}

#[test]
fn diff3_hand_written_cases() {
    type Row = (
        &'static str,
        Vec<String>,
        Vec<String>,
        Vec<String>,
        Vec<Diff3Region>,
    );
    let rows: Vec<Row> = vec![
        (
            "adjacent edits conflict",
            v!["a", "B", "c"],
            v!["a", "b", "c"],
            v!["a", "b", "C"],
            vec![
                ok(v!["a"]),
                conflict(v!["B", "c"], v!["b", "c"], v!["b", "C"]),
            ],
        ),
        (
            "appends at the same place",
            v!["a", "b", "c", "x"],
            v!["a", "b", "c"],
            v!["a", "b", "c", "y"],
            vec![ok(v!["a", "b", "c"]), conflict(v!["x"], v![], v!["y"])],
        ),
        (
            "both lines changed",
            v!["A", "b"],
            v!["a", "b"],
            v!["a", "B"],
            vec![conflict(v!["A", "b"], v!["a", "b"], v!["a", "B"])],
        ),
        (
            "delete vs modify",
            v!["a", "c"],
            v!["a", "b", "c"],
            v!["a", "B", "c"],
            vec![ok(v!["a"]), conflict(v![], v!["b"], v!["B"]), ok(v!["c"])],
        ),
        (
            "emptied vs appended",
            v![],
            v!["a"],
            v!["a", "b"],
            vec![conflict(v![], v!["a"], v!["a", "b"])],
        ),
        (
            "empty base",
            v!["x", "y"],
            v![],
            v!["y", "z"],
            vec![conflict(v!["x", "y"], v![], v!["y", "z"])],
        ),
        (
            "same change on both sides",
            v!["a", "B", "c"],
            v!["a", "b", "c"],
            v!["a", "B", "c"],
            vec![ok(v!["a", "B", "c"])],
        ),
        (
            "one-sided append",
            v!["a", "b"],
            v!["a", "b"],
            v!["a", "b", "c"],
            vec![ok(v!["a", "b", "c"])],
        ),
        (
            "single line, both changed",
            v!["L"],
            v!["o"],
            v!["R"],
            vec![conflict(v!["L"], v!["o"], v!["R"])],
        ),
        (
            "far apart edits",
            v!["A", "b", "c", "d"],
            v!["a", "b", "c", "d"],
            v!["a", "b", "c", "D"],
            vec![ok(v!["A", "b", "c", "D"])],
        ),
        ("all empty", v![], v![], v![], vec![]),
    ];
    for (name, a, o, b, expected) in rows {
        assert_eq!(diff3_regions(&a, &o, &b, DIFF_BUDGET), expected, "{name}");
    }
}

#[test]
fn diff3_matches_node_diff3_on_random_edits() {
    let mut r = Mt19937::new(2026);
    for round in 0..400 {
        let n = r.below(30);
        let mut base = Vec::new();
        for i in 0..n {
            base.push(if round % 2 == 0 {
                format!("linia {i} — źdźbło")
            } else {
                ALPHABET[r.below(ALPHABET.len())].to_owned()
            });
        }
        let a = derive(&mut r, &base, "L");
        let b = if round % 3 == 0 {
            derive(&mut r, &base, "L")
        } else {
            derive(&mut r, &base, "R")
        };
        assert_eq!(
            diff3_regions(&a, &base, &b, DIFF_BUDGET),
            reference_diff3(&a, &base, &b),
            "round {round}"
        );
    }
}

#[test]
fn diff3_one_sided_edits_are_taken_completely() {
    let mut r = Mt19937::new(2026);
    for _ in 0..200 {
        let n = r.below(30);
        let base: Vec<String> = (0..n).map(|i| format!("linia {i} — źdźbło")).collect();
        let a = derive(&mut r, &base, "L");
        let b = derive(&mut r, &base, "R");
        assert_eq!(
            merged_lines(&diff3_regions(&a, &base, &base, DIFF_BUDGET)),
            (a.clone(), true)
        );
        assert_eq!(
            merged_lines(&diff3_regions(&base, &base, &b, DIFF_BUDGET)),
            (b.clone(), true)
        );
        assert_eq!(
            merged_lines(&diff3_regions(&a, &base, &a, DIFF_BUDGET)),
            (a.clone(), true)
        );
    }
}

#[test]
fn diff3_disjoint_edits_merge_cleanly() {
    let mut r = Mt19937::new(1410);
    for _ in 0..200 {
        let n = 6 + r.below(30);
        let base: Vec<String> = (0..n).map(|i| format!("wiersz {i} ąćę")).collect();
        let mid = n / 2;
        let head = base[..mid - 1].to_vec();
        let gap = base[mid - 1..mid + 1].to_vec();
        let tail = base[mid + 1..].to_vec();
        let local_head = derive(&mut r, &head, "L");
        let mut remote_tail = derive(&mut r, &tail, "R");
        remote_tail.retain(|l| !l.ends_with("-na-początku"));
        let a = [local_head.clone(), gap.clone(), tail.clone()].concat();
        let b = [head.clone(), gap.clone(), remote_tail.clone()].concat();
        let (merged, clean) = merged_lines(&diff3_regions(&a, &base, &b, DIFF_BUDGET));
        assert!(clean);
        assert_eq!(merged, [local_head, gap, remote_tail].concat());
    }
}
