//! Line diff (`diff.h`): Myers' O((N+M)·D) algorithm with linear-space bisection, common
//! prefix/suffix trimming and a work budget, and the diff3 region split built on it.
//!
//! The budget bounds pathological inputs (huge, completely different texts): when it runs out
//! the remaining range is reported as fully changed, which can only turn a clean merge into a
//! conflict, never lose text. Iterative (no recursion), so very long notes cannot overflow the
//! stack.

use std::collections::BTreeMap;

/// A run of differing lines: `a[a_start, a_start + a_length)` became `b[b_start, b_start + b_length)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiffHunk {
    pub a_start: usize,
    pub a_length: usize,
    pub b_start: usize,
    pub b_length: usize,
}

/// Default work budget per diff (inner-loop steps; well under a second on a Raspberry Pi 4).
pub const DIFF_BUDGET: i64 = 8_000_000;

/// One part of a two-way comparison: lines common to both, or lines only in `a` / only in `b`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommPart {
    pub common: bool,
    /// When `common`.
    pub common_lines: Vec<String>,
    /// Otherwise (either may be empty).
    pub a: Vec<String>,
    pub b: Vec<String>,
}

/// One region of a three-way comparison of `a` (local) and `b` (remote) against `o` (base).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Diff3Region {
    pub conflict: bool,
    /// Merged lines of a stable region.
    pub ok: Vec<String>,
    /// The three versions of a conflicting region.
    pub a: Vec<String>,
    pub o: Vec<String>,
    pub b: Vec<String>,
}

type Ids = Vec<u32>;

/// Lines to integer ids; one shared map so equal lines get equal ids in every sequence.
fn intern<'a>(lines: &'a [String], ids: &mut BTreeMap<&'a str, u32>) -> Ids {
    lines
        .iter()
        .map(|line| {
            let next = ids.len() as u32;
            *ids.entry(line.as_str()).or_insert(next)
        })
        .collect()
}

struct DiffContext<'a> {
    a: &'a [u32],
    b: &'a [u32],
    ma: Vec<usize>,
    mb: Vec<usize>,
    budget: i64,
}

/// A split point on an optimal edit path of a[a_lo,a_hi) / b[b_lo,b_hi), found by running Myers'
/// search from both ends until the paths overlap (the "middle snake"). Absolute indexes, or
/// `None` when the budget runs out (the range then counts as fully changed).
fn bisect(
    ctx: &mut DiffContext<'_>,
    a_lo: usize,
    a_hi: usize,
    b_lo: usize,
    b_hi: usize,
) -> Option<(usize, usize)> {
    let (a, b) = (ctx.a, ctx.b);
    let n = (a_hi - a_lo) as isize;
    let m = (b_hi - b_lo) as isize;
    let (a_lo_i, b_lo_i, a_hi_i, b_hi_i) =
        (a_lo as isize, b_lo as isize, a_hi as isize, b_hi as isize);
    let max_d = (n + m + 1) / 2;
    let offset = max_d;
    let size = 2 * max_d + 2;
    let mut v1 = vec![-1isize; size as usize];
    let mut v2 = vec![-1isize; size as usize];
    v1[(offset + 1) as usize] = 0;
    v2[(offset + 1) as usize] = 0;
    let delta = n - m;
    let front = delta % 2 != 0;
    let (mut k1start, mut k1end, mut k2start, mut k2end) = (0isize, 0isize, 0isize, 0isize);
    let at = |v: &[isize], i: isize| v[i as usize];
    let ai = |i: isize| a[i as usize];
    let bi = |i: isize| b[i as usize];
    for d in 0..max_d {
        if ctx.budget <= 0 {
            return None;
        }
        // Forward search.
        let mut k1 = -d + k1start;
        while k1 <= d - k1end {
            let k1o = offset + k1;
            let mut x1 = if k1 == -d || (k1 != d && at(&v1, k1o - 1) < at(&v1, k1o + 1)) {
                at(&v1, k1o + 1)
            } else {
                at(&v1, k1o - 1) + 1
            };
            let mut y1 = x1 - k1;
            let snake_start = x1;
            while x1 < n && y1 < m && ai(a_lo_i + x1) == bi(b_lo_i + y1) {
                x1 += 1;
                y1 += 1;
            }
            ctx.budget -= (1 + x1 - snake_start) as i64;
            v1[k1o as usize] = x1;
            if x1 > n {
                k1end += 2;
            } else if y1 > m {
                k1start += 2;
            } else if front {
                let k2o = offset + delta - k1;
                if k2o >= 0 && k2o < size && at(&v2, k2o) != -1 && x1 >= n - at(&v2, k2o) {
                    return Some(((a_lo_i + x1) as usize, (b_lo_i + y1) as usize));
                }
            }
            k1 += 2;
        }
        // Reverse search.
        let mut k2 = -d + k2start;
        while k2 <= d - k2end {
            let k2o = offset + k2;
            let mut x2 = if k2 == -d || (k2 != d && at(&v2, k2o - 1) < at(&v2, k2o + 1)) {
                at(&v2, k2o + 1)
            } else {
                at(&v2, k2o - 1) + 1
            };
            let mut y2 = x2 - k2;
            let snake_start = x2;
            while x2 < n && y2 < m && ai(a_hi_i - x2 - 1) == bi(b_hi_i - y2 - 1) {
                x2 += 1;
                y2 += 1;
            }
            ctx.budget -= (1 + x2 - snake_start) as i64;
            v2[k2o as usize] = x2;
            if x2 > n {
                k2end += 2;
            } else if y2 > m {
                k2start += 2;
            } else if !front {
                let k1o = offset + delta - k2;
                if k1o >= 0 && k1o < size && at(&v1, k1o) != -1 {
                    let x1 = at(&v1, k1o);
                    let y1 = offset + x1 - k1o;
                    if x1 >= n - x2 {
                        return Some(((a_lo_i + x1) as usize, (b_lo_i + y1) as usize));
                    }
                }
            }
            k2 += 2;
        }
    }
    None
}

/// The matching lines of a[a_lo,a_hi) and b[b_lo,b_hi) into `ctx.ma` / `ctx.mb`, in order.
/// Iterative: a stack of pending ranges and pending suffix matches.
fn diff_range(ctx: &mut DiffContext<'_>, a_hi0: usize, b_hi0: usize) {
    struct Task {
        /// Record `count` matches starting at (a_lo, b_lo).
        emit: bool,
        a_lo: usize,
        a_hi: usize,
        b_lo: usize,
        b_hi: usize,
        count: usize,
    }
    let mut stack = vec![Task {
        emit: false,
        a_lo: 0,
        a_hi: a_hi0,
        b_lo: 0,
        b_hi: b_hi0,
        count: 0,
    }];
    while let Some(task) = stack.pop() {
        if task.emit {
            for i in 0..task.count {
                ctx.ma.push(task.a_lo + i);
                ctx.mb.push(task.b_lo + i);
            }
            continue;
        }
        let (mut a_lo, mut b_lo, a_hi, b_hi) = (task.a_lo, task.b_lo, task.a_hi, task.b_hi);
        while a_lo < a_hi && b_lo < b_hi && ctx.a[a_lo] == ctx.b[b_lo] {
            ctx.ma.push(a_lo);
            ctx.mb.push(b_lo);
            a_lo += 1;
            b_lo += 1;
        }
        let mut suffix = 0;
        while a_lo + suffix < a_hi
            && b_lo + suffix < b_hi
            && ctx.a[a_hi - 1 - suffix] == ctx.b[b_hi - 1 - suffix]
        {
            suffix += 1;
        }
        let a_end = a_hi - suffix;
        let b_end = b_hi - suffix;
        // Processed in reverse push order: left part, right part, then the common suffix.
        if suffix > 0 {
            stack.push(Task {
                emit: true,
                a_lo: a_end,
                a_hi: 0,
                b_lo: b_end,
                b_hi: 0,
                count: suffix,
            });
        }
        if a_lo < a_end && b_lo < b_end {
            let split = bisect(ctx, a_lo, a_end, b_lo, b_end);
            // A split at either corner would not shrink the problem: treat as fully changed.
            if let Some((sa, sb)) = split
                && !(sa == a_lo && sb == b_lo)
                && !(sa == a_end && sb == b_end)
            {
                stack.push(Task {
                    emit: false,
                    a_lo: sa,
                    a_hi: a_end,
                    b_lo: sb,
                    b_hi: b_end,
                    count: 0,
                });
                stack.push(Task {
                    emit: false,
                    a_lo,
                    a_hi: sa,
                    b_lo,
                    b_hi: sb,
                    count: 0,
                });
            }
        }
    }
}

fn match_ids(a: &[u32], b: &[u32], budget: i64) -> (Vec<usize>, Vec<usize>) {
    let mut ctx = DiffContext {
        a,
        b,
        ma: Vec::new(),
        mb: Vec::new(),
        budget,
    };
    diff_range(&mut ctx, a.len(), b.len());
    (ctx.ma, ctx.mb)
}

fn hunks_from_matches(
    m: &(Vec<usize>, Vec<usize>),
    a_length: usize,
    b_length: usize,
) -> Vec<DiffHunk> {
    let mut out = Vec::new();
    let (mut pa, mut pb) = (0usize, 0usize);
    let count = m.0.len();
    for i in 0..=count {
        let ia = if i < count { m.0[i] } else { a_length };
        let ib = if i < count { m.1[i] } else { b_length };
        if ia > pa || ib > pb {
            out.push(DiffHunk {
                a_start: pa,
                a_length: ia - pa,
                b_start: pb,
                b_length: ib - pb,
            });
        }
        pa = ia + 1;
        pb = ib + 1;
    }
    out
}

/// `list[start, end)` — empty when `end <= start` (like JavaScript's slice).
fn slice(list: &[String], start: isize, end: isize) -> Vec<String> {
    if end > start {
        mid(list, start, end - start)
    } else {
        Vec::new()
    }
}

/// `QList::mid(pos, len)`: clamped to the list.
fn mid(list: &[String], pos: isize, len: isize) -> Vec<String> {
    let n = list.len() as isize;
    let start = pos.clamp(0, n);
    let end = pos.saturating_add(len).clamp(start, n);
    list[start as usize..end as usize].to_vec()
}

/// Differences between two line lists as hunks in order; lines between hunks are equal.
pub fn diff_lines(a: &[String], b: &[String], budget: i64) -> Vec<DiffHunk> {
    let mut ids = BTreeMap::new();
    let ia = intern(a, &mut ids);
    let ib = intern(b, &mut ids);
    hunks_from_matches(&match_ids(&ia, &ib, budget), a.len(), b.len())
}

/// Two-way comparison in document order (like node-diff3's diffComm).
pub fn diff_comm(a: &[String], b: &[String], budget: i64) -> Vec<CommPart> {
    let mut out = Vec::new();
    let mut pa = 0;
    for h in diff_lines(a, b, budget) {
        if h.a_start > pa {
            out.push(CommPart {
                common: true,
                common_lines: a[pa..h.a_start].to_vec(),
                ..CommPart::default()
            });
        }
        out.push(CommPart {
            a: a[h.a_start..h.a_start + h.a_length].to_vec(),
            b: b[h.b_start..h.b_start + h.b_length].to_vec(),
            ..CommPart::default()
        });
        pa = h.a_start + h.a_length;
    }
    if pa < a.len() {
        out.push(CommPart {
            common: true,
            common_lines: a[pa..].to_vec(),
            ..CommPart::default()
        });
    }
    out
}

struct SideHunk {
    from_a: bool,
    o_start: isize,
    o_length: isize,
    s_start: isize,
    s_length: isize,
}

/// Three-way regions (semantics of node-diff3's diff3Merge with excludeFalseConflicts): a
/// change of one side is taken; overlapping or adjacent changes of both sides form a conflict
/// region unless both made the same change. Adjacent stable lines are joined.
pub fn diff3_regions(a: &[String], o: &[String], b: &[String], budget: i64) -> Vec<Diff3Region> {
    let mut ids = BTreeMap::new();
    let io = intern(o, &mut ids);
    let ia = intern(a, &mut ids);
    let ib = intern(b, &mut ids);
    let side_hunks = |from_a: bool, side: &[u32], length: usize| {
        hunks_from_matches(&match_ids(&io, side, budget), o.len(), length)
            .into_iter()
            .map(move |h| SideHunk {
                from_a,
                o_start: h.a_start as isize,
                o_length: h.a_length as isize,
                s_start: h.b_start as isize,
                s_length: h.b_length as isize,
            })
    };
    let mut hunks: Vec<SideHunk> = side_hunks(true, &ia, a.len()).collect();
    hunks.extend(side_hunks(false, &ib, b.len()));
    // Stable: for equal starts the local hunk comes first (like node-diff3).
    hunks.sort_by_key(|h| h.o_start);

    let mut regions = Vec::new();
    let mut ok_buffer: Vec<String> = Vec::new();
    let flush_ok = |regions: &mut Vec<Diff3Region>, ok_buffer: &mut Vec<String>| {
        if !ok_buffer.is_empty() {
            regions.push(Diff3Region {
                ok: std::mem::take(ok_buffer),
                ..Diff3Region::default()
            });
        }
    };
    let mut current = 0isize;
    // Running (side index - base index) offsets after the hunks processed so far.
    let (mut da, mut db) = (0isize, 0isize);
    let mut i = 0;
    while i < hunks.len() {
        let first = &hunks[i];
        let region_start = first.o_start;
        let mut region_end = first.o_start + first.o_length;
        let mut j = i + 1;
        while j < hunks.len() && hunks[j].o_start <= region_end {
            region_end = region_end.max(hunks[j].o_start + hunks[j].o_length);
            j += 1;
        }
        ok_buffer.extend(slice(o, current, region_start));
        let a_start = region_start + da;
        let b_start = region_start + db;
        for h in &hunks[i..j] {
            *(if h.from_a { &mut da } else { &mut db }) += h.s_length - h.o_length;
        }
        if j - i == 1 {
            let source = if first.from_a { a } else { b };
            ok_buffer.extend(mid(source, first.s_start, first.s_length));
        } else {
            let a_content = slice(a, a_start, region_end + da);
            let b_content = slice(b, b_start, region_end + db);
            if a_content == b_content {
                ok_buffer.extend(a_content);
            } else {
                flush_ok(&mut regions, &mut ok_buffer);
                regions.push(Diff3Region {
                    conflict: true,
                    a: a_content,
                    o: slice(o, region_start, region_end),
                    b: b_content,
                    ok: Vec::new(),
                });
            }
        }
        current = region_end;
        i = j;
    }
    if current < o.len() as isize {
        ok_buffer.extend_from_slice(&o[current as usize..]);
    }
    flush_ok(&mut regions, &mut ok_buffer);
    regions
}
