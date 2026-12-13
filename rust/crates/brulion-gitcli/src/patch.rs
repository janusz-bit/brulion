//! One file's unified diff into hunks, the hunks that change a range of lines, a patch of some
//! of them for `git apply`, git's conflict markers (C++ `patch.cpp`).

use crate::{FilePatch, Hunk};

/// One "a[,b]" of a hunk header: the start and the count (1 without one).
fn range(text: &[u8]) -> Option<(i32, i32)> {
    let comma = text.iter().position(|&b| b == b',');
    let start = brulion_qt::bytes_to_i32(comma.map_or(text, |c| &text[..c])).filter(|&s| s >= 0)?;
    let Some(comma) = comma else {
        return Some((start, 1));
    };
    let count = brulion_qt::bytes_to_i32(&text[comma + 1..]).filter(|&c| c >= 0)?;
    Some((start, count))
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

/// "@@ -a[,b] +c[,d] @@[ section]": `None` when it does not read.
fn parse_hunk_header(line: &[u8]) -> Option<Hunk> {
    if !line.starts_with(b"@@ -") {
        return None;
    }
    let close = find(line, b" @@", 4)?;
    let ranges = &line[4..close];
    let plus = find(ranges, b" +", 0)?;
    let (old_start, old_lines) = range(&ranges[..plus])?;
    let (new_start, new_lines) = range(&ranges[plus + 2..])?;
    let section = &line[close + 3..];
    let section = section.strip_prefix(b" ").unwrap_or(section);
    Some(Hunk {
        old_start,
        old_lines,
        new_start,
        new_lines,
        section: section.to_vec(),
        ..Hunk::default()
    })
}

fn kind_of(line: &[u8]) -> u8 {
    line.first().copied().unwrap_or(b' ')
}

/// The lines the hunk changes on each side (Hunk::old_first …).
fn mark_changed(h: &mut Hunk) {
    // (Numbers wrap as the C++ ints do on a garbled header's huge starts.)
    let mut o = if h.old_lines == 0 {
        h.old_start.wrapping_add(1)
    } else {
        h.old_start
    };
    let mut n = if h.new_lines == 0 {
        h.new_start.wrapping_add(1)
    } else {
        h.new_start
    };
    let mark = |line: i32, first: &mut i32, last: &mut i32| {
        if *first == 0 || line < *first {
            *first = line;
        }
        if line > *last {
            *last = line;
        }
    };
    // (A line replaced — deleted, then inserted — counts at the deleted line on the old side and
    // at the inserted one on the new side.)
    let mut previous = b' ';
    for line in &h.lines {
        let kind = kind_of(line);
        if kind == b'-' {
            mark(o, &mut h.old_first, &mut h.old_last);
            let at = if previous == b'+' {
                n.wrapping_sub(1)
            } else {
                n
            };
            mark(at, &mut h.new_first, &mut h.new_last);
            o = o.wrapping_add(1);
        } else if kind == b'+' {
            mark(n, &mut h.new_first, &mut h.new_last);
            let at = if previous == b'-' {
                o.wrapping_sub(1)
            } else {
                o
            };
            mark(at, &mut h.old_first, &mut h.old_last);
            n = n.wrapping_add(1);
        } else if kind == b' ' {
            o = o.wrapping_add(1);
            n = n.wrapping_add(1);
        }
        if kind != b'\\' {
            previous = match kind {
                b'+' | b'-' if previous == b'-' && kind == b'+' => b'-',
                b'+' | b'-' => kind,
                _ => b' ',
            };
        }
    }
}

/// The first file of a unified diff; hunks whose counts do not add up are dropped.
pub fn parse_patch(data: &[u8]) -> FilePatch {
    parse_patch_inner(data, false)
}

/// Like [`parse_patch`], for bounded diff previews truncated at EOF: preserves the final hunk's
/// valid lines collected before the byte cap instead of dropping the entire hunk when its header
/// counts exceed the truncated tail.
pub fn parse_patch_preview(data: &[u8]) -> FilePatch {
    parse_patch_inner(data, true)
}

fn parse_patch_inner(data: &[u8], allow_truncated_tail: bool) -> FilePatch {
    let mut patch = FilePatch::default();
    let mut lines: Vec<&[u8]> = data.split(|&b| b == b'\n').collect();
    if data.is_empty() || data.ends_with(b"\n") {
        lines.pop(); // (no line after the last newline)
    }
    let mut i = 0;
    let mut seen_diff = false;
    while i < lines.len() {
        let line = lines[i];
        if line.starts_with(b"@@ ") {
            break;
        }
        if line.starts_with(b"diff --git ") {
            if seen_diff {
                return patch; // (a second file: only the first one's)
            }
            seen_diff = true;
        }
        if line.starts_with(b"Binary files ") || line.starts_with(b"GIT binary patch") {
            patch.binary = true;
        }
        patch.header.extend_from_slice(line);
        patch.header.push(b'\n');
        i += 1;
    }
    while i < lines.len() {
        let line = lines[i];
        if line.starts_with(b"diff --git ") {
            break;
        }
        let Some(mut h) = parse_hunk_header(line) else {
            i += 1;
            continue;
        };
        i += 1;
        let mut old_left = h.old_lines;
        let mut new_left = h.new_lines;
        let mut fits = true;
        while i < lines.len() && (old_left > 0 || new_left > 0) {
            let l = lines[i];
            let kind = kind_of(l);
            if kind == b' ' && old_left > 0 && new_left > 0 {
                old_left -= 1;
                new_left -= 1;
            } else if kind == b'-' && old_left > 0 {
                old_left -= 1;
            } else if kind == b'+' && new_left > 0 {
                new_left -= 1;
            } else if kind != b'\\' {
                fits = false;
                break;
            }
            h.lines.push(if l.is_empty() {
                b" ".to_vec()
            } else {
                l.to_vec()
            });
            i += 1;
        }
        // "\ No newline at end of file" after the last line.
        while i < lines.len() && lines[i].starts_with(b"\\") {
            h.lines.push(lines[i].to_vec());
            i += 1;
        }
        if !fits || old_left > 0 || new_left > 0 {
            if allow_truncated_tail && fits && i == lines.len() && !h.lines.is_empty() {
                mark_changed(&mut h);
                patch.hunks.push(h);
                break;
            }
            continue; // (counts that do not add up: a truncated or garbled hunk)
        }
        mark_changed(&mut h);
        patch.hunks.push(h);
    }
    patch
}

/// The hunks of `patch` that change a line of [first, last] (1-based) on the new side
/// (`new_side`) or the old one.
pub fn hunks_touching(patch: &FilePatch, first: i32, last: i32, new_side: bool) -> Vec<usize> {
    let (first, last) = if last < first {
        (last, first)
    } else {
        (first, last)
    };
    patch
        .hunks
        .iter()
        .enumerate()
        .filter(|(_, h)| {
            let (a, b) = if new_side {
                (h.new_first, h.new_last)
            } else {
                (h.old_first, h.old_last)
            };
            a > 0 && a <= last && first <= b
        })
        .map(|(i, _)| i)
        .collect()
}

/// A line of a hunk being cut: as written, chosen or not ("\\ No newline" markers ride with
/// theirs).
struct CutLine {
    line: Vec<u8>,
    chosen: bool,
    markers: Vec<Vec<u8>>,
}

/// One changed line of a block written to `out` as the target keeps it: chosen as it is; not
/// chosen, as context where the target has it (`keep_as_context`), else left out. Its markers
/// ride with it.
fn put_line(l: &CutLine, keep_as_context: bool, out: &mut Vec<Vec<u8>>, changed: &mut bool) {
    if !l.chosen && !keep_as_context {
        return;
    }
    if l.chosen {
        out.push(l.line.clone());
    } else {
        let mut context = vec![b' '];
        context.extend_from_slice(l.line.get(1..).unwrap_or_default());
        out.push(context);
    }
    out.extend(l.markers.iter().cloned());
    *changed = *changed || l.chosen;
}

/// One block of changes (its deletions and insertions) written to `out`, pair by pair — the
/// k-th deletion, then the k-th insertion — so a change not chosen keeps its place beside the
/// chosen ones: forward a deletion not chosen is context and an insertion not chosen goes,
/// reversed the other way.
fn flush_block(
    dels: &mut Vec<CutLine>,
    ins: &mut Vec<CutLine>,
    reverse: bool,
    out: &mut Vec<Vec<u8>>,
    changed: &mut bool,
) {
    for k in 0..dels.len().max(ins.len()) {
        if let Some(d) = dels.get(k) {
            put_line(d, !reverse, out, changed);
        }
        if let Some(n) = ins.get(k) {
            put_line(n, reverse, out, changed);
        }
    }
    dels.clear();
    ins.clear();
}

/// The lines of a hunk counted on one side (`side` b'-' the old one, b'+' the new one).
fn count_side(lines: &[Vec<u8>], side: u8) -> i32 {
    lines
        .iter()
        .filter(|l| l.is_empty() || l[0] == b' ' || l[0] == side)
        .count() as i32
}

/// The chosen ranges of [`lines_only`]: a line `n` of a side is chosen when it is in
/// [first, last].
struct Chosen {
    old_first: i32,
    old_last: i32,
    new_first: i32,
    new_last: i32,
}

impl Chosen {
    fn old(&self, n: i32) -> bool {
        self.old_first > 0 && n >= self.old_first && n <= self.old_last
    }

    fn fresh(&self, n: i32) -> bool {
        self.new_first > 0 && n >= self.new_first && n <= self.new_last
    }
}

/// Which list a "\\ No newline" marker belongs to (the C++ `last` pointer).
#[derive(Clone, Copy, PartialEq)]
enum Last {
    None,
    Dels,
    Ins,
}

/// One hunk cut to its chosen changes ([`lines_only`]); `None` when none is left.
fn cut_hunk(hunk: &Hunk, chosen: &Chosen, reverse: bool) -> Option<Hunk> {
    let mut out = hunk.clone();
    out.lines.clear();
    let (mut old_no, mut new_no) = (hunk.old_start, hunk.new_start);
    let (mut dels, mut ins): (Vec<CutLine>, Vec<CutLine>) = (Vec::new(), Vec::new());
    let mut last = Last::None;
    let mut changed = false;
    for line in &hunk.lines {
        let kind = kind_of(line);
        if kind == b'\\' {
            let list = match last {
                Last::Dels => dels.last_mut(),
                Last::Ins => ins.last_mut(),
                Last::None => None,
            };
            match list {
                Some(l) => l.markers.push(line.clone()),
                None => out.lines.push(line.clone()),
            }
            continue;
        }
        if kind == b'-' || kind == b'+' {
            let cut = CutLine {
                line: line.clone(),
                chosen: if kind == b'-' {
                    chosen.old(old_no)
                } else {
                    chosen.fresh(new_no)
                },
                markers: Vec::new(),
            };
            if kind == b'-' {
                dels.push(cut);
                last = Last::Dels;
            } else {
                ins.push(cut);
                last = Last::Ins;
            }
        } else {
            flush_block(&mut dels, &mut ins, reverse, &mut out.lines, &mut changed);
            out.lines.push(line.clone());
            last = Last::None;
        }
        old_no = old_no.wrapping_add(i32::from(kind != b'+'));
        new_no = new_no.wrapping_add(i32::from(kind != b'-'));
    }
    flush_block(&mut dels, &mut ins, reverse, &mut out.lines, &mut changed);
    out.old_lines = count_side(&out.lines, b'-');
    out.new_lines = count_side(&out.lines, b'+');
    changed.then_some(out)
}

/// `patch` cut to the changes of single lines: a deletion of an old line of
/// [old_first, old_last], an insertion of a new line of [new_first, new_last] (0, 0: none of
/// that side); the other changes left as the target file has them — forward (to apply onto the
/// old side) a deletion not chosen becomes context and an insertion goes, with `reverse` (`git
/// apply -R` onto the new side) the other way round —; the counts made again, hunks without a
/// chosen change left out.
pub fn lines_only(
    patch: &FilePatch,
    old_first: i32,
    old_last: i32,
    new_first: i32,
    new_last: i32,
    reverse: bool,
) -> FilePatch {
    let chosen = Chosen {
        old_first,
        old_last,
        new_first,
        new_last,
    };
    FilePatch {
        header: patch.header.clone(),
        hunks: patch
            .hunks
            .iter()
            .filter_map(|h| cut_hunk(h, &chosen, reverse))
            .collect(),
        binary: patch.binary,
    }
}

/// A patch of the header and the hunks `indexes` alone, for `git apply`: the new sides' starts
/// counted again as if only they were applied — with `reverse` (`git apply -R`, to a file that
/// has all of them) the old sides' instead. Empty when no index is a hunk.
pub fn patch_of(patch: &FilePatch, indexes: &[usize], reverse: bool) -> Vec<u8> {
    let mut chosen: Vec<usize> = Vec::new();
    for &i in indexes {
        if i < patch.hunks.len() && !chosen.contains(&i) {
            chosen.push(i);
        }
    }
    if chosen.is_empty() || patch.header.is_empty() {
        return Vec::new();
    }
    chosen.sort_unstable();
    let mut out = patch.header.clone();
    // The side the patch is applied to keeps its starts (`from`); the other side's start is the
    // hunk's own offset moved by the chosen hunks before it only (and by one for a side with no
    // lines, which git counts from the line before) — the hunks left out move nothing.
    let mut moved_by_all = 0i32;
    let mut moved_by_chosen = 0i32;
    let mut next = 0;
    for (i, h) in patch.hunks.iter().enumerate() {
        let from_start = if reverse { h.new_start } else { h.old_start };
        let to_start = if reverse { h.old_start } else { h.new_start };
        let grows = if reverse {
            h.old_lines.wrapping_sub(h.new_lines)
        } else {
            h.new_lines.wrapping_sub(h.old_lines)
        };
        let own = to_start.wrapping_sub(from_start).wrapping_sub(moved_by_all);
        moved_by_all = moved_by_all.wrapping_add(grows);
        if next >= chosen.len() || chosen[next] != i {
            continue;
        }
        next += 1;
        let start = from_start.wrapping_add(own).wrapping_add(moved_by_chosen);
        moved_by_chosen = moved_by_chosen.wrapping_add(grows);
        let old_start = if reverse { start } else { h.old_start };
        let new_start = if reverse { h.new_start } else { start };
        out.extend_from_slice(
            format!(
                "@@ -{old_start},{} +{new_start},{} @@",
                h.old_lines, h.new_lines
            )
            .as_bytes(),
        );
        if !h.section.is_empty() {
            out.push(b' ');
            out.extend_from_slice(&h.section);
        }
        out.push(b'\n');
        for line in &h.lines {
            out.extend_from_slice(line);
            out.push(b'\n');
        }
    }
    out
}

/// A line starts with a conflict marker of git's ("<<<<<<< " or ">>>>>>> ", or the marker
/// alone).
pub fn has_conflict_markers(data: &[u8]) -> bool {
    let mut lines = data.split(|&b| b == b'\n').peekable();
    while let Some(line) = lines.next() {
        if lines.peek().is_none() && line.is_empty() {
            break; // (no line after the last newline)
        }
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if (line.starts_with(b"<<<<<<<") || line.starts_with(b">>>>>>>"))
            && (line.len() == 7 || line[7] == b' ')
        {
            return true;
        }
    }
    false
}
