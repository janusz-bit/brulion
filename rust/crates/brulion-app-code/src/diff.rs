//! Line diffs: Myers' O(ND) algorithm on interned tokens — the port of `ui::diffSequences`
//! (`src/app/ui/diffhelper.cpp`), which the changes panel's rows are made of. The rest of
//! `DiffHelper` (BDiffView's rows, the merge view's hunks) belongs to the ui area and is not here.

/// One step of an edit script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffKind {
    /// In both sequences.
    Equal,
    /// In the old one only.
    Delete,
    /// In the new one only.
    Insert,
}

/// One step of an edit script: the indexes are -1 where the side has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiffOp {
    pub kind: DiffKind,
    /// Index into the old sequence (Equal, Delete).
    pub old_index: i32,
    /// Index into the new sequence (Equal, Insert).
    pub new_index: i32,
}

/// The cost beyond which the middle part is reported as one block of deletions and one of
/// insertions.
pub const DEFAULT_MAX_COST: i32 = 2000;

/// Myers' greedy algorithm on `a` / `b` (no common prefix or suffix expected). Appends the ops
/// with their indexes shifted by `offset`; false (nothing appended) when the edit distance exceeds
/// `max_cost`.
fn myers(a: &[i32], b: &[i32], offset: i32, max_cost: i32, out: &mut Vec<DiffOp>) -> bool {
    let n = a.len() as i32;
    let m = b.len() as i32;
    let limit = (n + m).min(max_cost);
    // furthest[k]: the furthest x on diagonal k (-limit - 1 … limit + 1) lives at base + k.
    let base = limit + 1;
    let mut furthest = vec![0i32; (limit * 2 + 3) as usize];
    // trace[d][k + d] = furthest[k] after step d.
    let mut trace: Vec<Vec<i32>> = Vec::new();
    let mut found = -1;
    let mut d = 0;
    while d <= limit && found < 0 {
        let mut k = -d;
        while k <= d {
            let down = k == -d
                || (k != d
                    && furthest[(base + k - 1) as usize] < furthest[(base + k + 1) as usize]);
            let mut x = if down {
                furthest[(base + k + 1) as usize]
            } else {
                furthest[(base + k - 1) as usize] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            furthest[(base + k) as usize] = x;
            if x >= n && y >= m {
                found = d;
                break;
            }
            k += 2;
        }
        trace.push(furthest[(base - d) as usize..=(base + d) as usize].to_vec());
        d += 1;
    }
    if found < 0 {
        return false;
    }

    let mut reversed: Vec<DiffOp> = Vec::new();
    let mut x = n;
    let mut y = m;
    let mut d = found;
    while d > 0 {
        // furthest[] after step d - 1: before(k) = trace[d - 1][k + d - 1].
        let before = &trace[(d - 1) as usize];
        let at = |k: i32| before[(k + d - 1) as usize];
        let k = x - y;
        let down = k == -d || (k != d && at(k - 1) < at(k + 1));
        let prev_k = if down { k + 1 } else { k - 1 };
        let prev_x = at(prev_k);
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            reversed.push(DiffOp {
                kind: DiffKind::Equal,
                old_index: offset + x - 1,
                new_index: offset + y - 1,
            });
            x -= 1;
            y -= 1;
        }
        if down {
            reversed.push(DiffOp {
                kind: DiffKind::Insert,
                old_index: -1,
                new_index: offset + y - 1,
            });
        } else {
            reversed.push(DiffOp {
                kind: DiffKind::Delete,
                old_index: offset + x - 1,
                new_index: -1,
            });
        }
        x = prev_x;
        y = prev_y;
        d -= 1;
    }
    while x > 0 && y > 0 {
        reversed.push(DiffOp {
            kind: DiffKind::Equal,
            old_index: offset + x - 1,
            new_index: offset + y - 1,
        });
        x -= 1;
        y -= 1;
    }
    reversed.reverse();
    out.extend(reversed);
    true
}

/// Within each run of non-equal ops, deletions before insertions (stable).
fn order_regions(ops: &mut [DiffOp]) {
    let mut i = 0;
    while i < ops.len() {
        if ops[i].kind == DiffKind::Equal {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < ops.len() && ops[j].kind != DiffKind::Equal {
            j += 1;
        }
        let mut region: Vec<DiffOp> = ops[i..j]
            .iter()
            .copied()
            .filter(|op| op.kind == DiffKind::Delete)
            .collect();
        region.extend(
            ops[i..j]
                .iter()
                .copied()
                .filter(|op| op.kind != DiffKind::Delete),
        );
        ops[i..j].copy_from_slice(&region);
        i = j;
    }
}

/// The minimal edit script between two sequences of interned tokens. Deletions come before
/// insertions within a changed region. When the edit distance exceeds `max_cost`, the middle part
/// is one block of deletions followed by one of insertions.
pub fn diff_sequences(a: &[i32], b: &[i32], max_cost: i32) -> Vec<DiffOp> {
    let n = a.len();
    let m = b.len();
    let mut pre = 0;
    while pre < n && pre < m && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < n - pre && suf < m - pre && a[n - 1 - suf] == b[m - 1 - suf] {
        suf += 1;
    }
    let mut ops: Vec<DiffOp> = Vec::with_capacity(n.max(m) + 8);
    for i in 0..pre {
        ops.push(DiffOp {
            kind: DiffKind::Equal,
            old_index: i as i32,
            new_index: i as i32,
        });
    }
    let an = n - pre - suf;
    let bm = m - pre - suf;
    // Only deletions or insertions in the middle, or more changes than max_cost: one block of each.
    let solved = an != 0
        && bm != 0
        && myers(
            &a[pre..pre + an],
            &b[pre..pre + bm],
            pre as i32,
            max_cost.max(1),
            &mut ops,
        );
    if !solved {
        for i in 0..an {
            ops.push(DiffOp {
                kind: DiffKind::Delete,
                old_index: (pre + i) as i32,
                new_index: -1,
            });
        }
        for j in 0..bm {
            ops.push(DiffOp {
                kind: DiffKind::Insert,
                old_index: -1,
                new_index: (pre + j) as i32,
            });
        }
    }
    for k in 0..suf {
        ops.push(DiffOp {
            kind: DiffKind::Equal,
            old_index: (n - suf + k) as i32,
            new_index: (m - suf + k) as i32,
        });
    }
    order_regions(&mut ops);
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applies(a: &[i32], b: &[i32], ops: &[DiffOp]) -> bool {
        let mut out = Vec::new();
        for op in ops {
            match op.kind {
                DiffKind::Equal => {
                    if a[op.old_index as usize] != b[op.new_index as usize] {
                        return false;
                    }
                    out.push(a[op.old_index as usize]);
                }
                DiffKind::Insert => out.push(b[op.new_index as usize]),
                DiffKind::Delete => {}
            }
        }
        out == b
    }

    fn cost(ops: &[DiffOp]) -> usize {
        ops.iter().filter(|op| op.kind != DiffKind::Equal).count()
    }

    #[test]
    fn minimal_scripts() {
        let rows: [(&[i32], &[i32], usize); 9] = [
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
        for (a, b, expected) in rows {
            let ops = diff_sequences(a, b, DEFAULT_MAX_COST);
            assert!(applies(a, b, &ops), "{a:?} -> {b:?}");
            assert_eq!(cost(&ops), expected, "{a:?} -> {b:?}");
        }
    }

    #[test]
    fn random_round_trips() {
        let mut seed: u32 = 12345;
        let mut next = || {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            ((seed >> 16) % 6) as i32
        };
        for round in 0..200 {
            let na = next() * 3;
            let nb = next() * 3;
            let a: Vec<i32> = (0..na).map(|_| next()).collect();
            let b: Vec<i32> = (0..nb).map(|_| next()).collect();
            let ops = diff_sequences(&a, &b, DEFAULT_MAX_COST);
            assert!(applies(&a, &b, &ops), "round {round}");
        }
    }

    #[test]
    fn cost_limit_gives_two_blocks() {
        let a: Vec<i32> = (0..300).collect();
        let b: Vec<i32> = (0..300).map(|i| 1000 + i).collect();
        let ops = diff_sequences(&a, &b, 10);
        assert!(applies(&a, &b, &ops));
        assert_eq!(cost(&ops), 600);
    }

    #[test]
    fn deletions_come_before_insertions() {
        // a x y b → a X Y b
        let ops = diff_sequences(&[0, 1, 2, 3], &[0, 4, 5, 3], DEFAULT_MAX_COST);
        let kinds: String = ops
            .iter()
            .map(|op| match op.kind {
                DiffKind::Equal => '=',
                DiffKind::Delete => '-',
                DiffKind::Insert => '+',
            })
            .collect();
        assert_eq!(kinds, "=--++=");
    }
}
