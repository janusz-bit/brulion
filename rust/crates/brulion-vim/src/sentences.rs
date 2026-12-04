//! Sentences: the motions ( and ), the text objects is and as. A sentence ends at '.', '!' or '?'
//! followed by the end of the line or a blank — closing brackets and quotes may stand between —
//! and an empty line is a boundary too (Vim's definition, :h sentence). Kept simple for text of
//! notes, Polish and English: a period does not end a sentence after a short list of
//! abbreviations ("np.", "tzn.", "itd.", "dr", "e.g."…), after the number of a list item ("1. ")
//! or when the next word on the line starts with a small letter ("około 5 kg. i tak").

use crate::chars::{char_at, char_before, is_letter, is_lower, prev_char_start, previous_boundary};
use crate::engine::{Ctx, Motion, MotionKind, Range};
use crate::{Buffer, Position};

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

fn is_terminator(c: u8) -> bool {
    c == b'.' || c == b'!' || c == b'?'
}

fn is_closer(c: char) -> bool {
    matches!(
        c,
        ')' | ']' | '"' | '\'' | '\u{201D}' | '\u{00BB}' | '\u{2019}' | '\u{203A}'
    )
}

fn first_non_blank_index(s: &str) -> usize {
    s.bytes().take_while(|&b| is_blank(b)).count()
}

/// The end of `s` without its trailing blanks, not before `from`.
fn text_end(s: &str, from: usize) -> usize {
    let mut e = s.len();
    while e > from && is_blank(s.as_bytes()[e - 1]) {
        e -= 1;
    }
    e.max(from)
}

/// Abbreviations a period after which does not end a sentence (lower case).
fn is_abbreviation(word: &str) -> bool {
    const KNOWN: &[&str] = &[
        "np", "tzn", "tj", "itd", "itp", "tzw", "ok", "dr", "prof", "mgr", "inż", "ul", "al", "pl",
        "godz", "tel", "nr", "wg", "zob", "por", "ang", "ks", "św", "płk", "gen", "mjr", "kpt",
        "im", "etc", "vs", "mr", "mrs", "ms", "jr", "sr", "st", "cf", "eg", "ie", "fig",
    ];
    KNOWN.contains(&word.to_lowercase().as_str())
}

/// Whether the terminator at `s[i]` ends a sentence; then the index after it and the closing
/// brackets and quotes that follow it.
fn ends_sentence_at(s: &str, i: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let c = *bytes.get(i)?;
    if !is_terminator(c) {
        return None;
    }
    let mut j = i + 1;
    while let Some(ch) = char_at(s, j).filter(|&ch| is_closer(ch)) {
        j += ch.len_utf8();
    }
    if j < s.len() && !is_blank(bytes[j]) {
        return None;
    }
    if c == b'.' {
        let mut w = i;
        while char_before(s, w).is_some_and(is_letter) {
            w = prev_char_start(s, w);
        }
        if w < i && is_abbreviation(&s[w..i]) {
            return None;
        }
        // "1. item": a number from the start of the line.
        let mut d = i;
        while d > 0 && bytes[d - 1].is_ascii_digit() {
            d -= 1;
        }
        if d < i && d == first_non_blank_index(s) {
            return None;
        }
        let mut k = j;
        while k < s.len() && is_blank(bytes[k]) {
            k += 1;
        }
        if char_at(s, k).is_some_and(is_lower) {
            return None;
        }
    }
    Some(j)
}

/// A line whose last text ends a sentence.
fn line_ends_sentence(s: &str) -> bool {
    let e = text_end(s, 0);
    let mut t = e;
    while char_before(s, t).is_some_and(is_closer) {
        t = prev_char_start(s, t);
    }
    if t == 0 {
        return false;
    }
    let t = prev_char_start(s, t);
    ends_sentence_at(s, t) == Some(e)
}

/// The sentences of a buffer, scanned from a known start.
struct Sentences<'a> {
    b: &'a dyn Buffer,
}

/// Where a sentence's text ends and where the next one starts (`has_next` false: the end of the
/// buffer).
struct SentenceAt {
    end: Position,
    next: Position,
    has_next: bool,
}

impl Sentences<'_> {
    fn last_line(&self) -> usize {
        self.b.line_count().saturating_sub(1)
    }

    /// A line from which scanning forward finds true sentence starts: after an empty line, or
    /// after a line that ends a sentence.
    fn window_start(&self, line: usize) -> usize {
        let mut l = line.min(self.last_line());
        if self.b.line(l).is_empty() {
            while l > 0 && self.b.line(l - 1).is_empty() {
                l -= 1;
            }
            return l;
        }
        while l > 0 {
            let prev = self.b.line(l - 1);
            if prev.is_empty() || line_ends_sentence(&prev) {
                break;
            }
            l -= 1;
        }
        l
    }

    /// The first sentence start of the window beginning at `line`.
    fn first_start(&self, line: usize) -> Position {
        let s = self.b.line(line);
        Position::new(
            line,
            if s.is_empty() {
                0
            } else {
                first_non_blank_index(&s).min(s.len())
            },
        )
    }

    /// The sentence starting at `start`.
    fn at(&self, start: Position) -> SentenceAt {
        let lines = self.b.line_count();
        let mut s = self.b.line(start.line);
        if s.is_empty() {
            // A run of empty lines is one boundary.
            let mut l = start.line + 1;
            while l < lines && self.b.line(l).is_empty() {
                l += 1;
            }
            let (next, has_next) = self.find_next_start(l);
            return SentenceAt {
                end: start,
                next,
                has_next,
            };
        }
        let mut l = start.line;
        let mut i = start.column;
        loop {
            while i < s.len() {
                if is_terminator(s.as_bytes()[i])
                    && let Some(after) = ends_sentence_at(&s, i)
                {
                    let end = Position::new(l, after);
                    let mut j = after;
                    while j < s.len() && is_blank(s.as_bytes()[j]) {
                        j += 1;
                    }
                    if j < s.len() {
                        return SentenceAt {
                            end,
                            next: Position::new(l, j),
                            has_next: true,
                        };
                    }
                    let (next, has_next) = self.find_next_start(l + 1);
                    return SentenceAt {
                        end,
                        next,
                        has_next,
                    };
                }
                i += 1;
            }
            let from = if l == start.line { start.column } else { 0 };
            if l + 1 >= lines {
                return SentenceAt {
                    end: Position::new(l, text_end(&s, from)),
                    next: Position::new(l, s.len()),
                    has_next: false,
                };
            }
            let following = self.b.line(l + 1);
            if following.is_empty() {
                return SentenceAt {
                    end: Position::new(l, text_end(&s, from)),
                    next: Position::new(l + 1, 0),
                    has_next: true,
                };
            }
            l += 1;
            s = following;
            i = 0;
        }
    }

    /// The smallest start after `p`.
    fn next_start_after(&self, p: Position) -> Option<Position> {
        let mut start = self.first_start(self.window_start(p.line));
        loop {
            if start > p {
                return Some(start);
            }
            let at = self.at(start);
            if !at.has_next || at.next <= start {
                return None;
            }
            start = at.next;
        }
    }

    /// The largest start before `p`.
    fn previous_start_before(&self, p: Position) -> Option<Position> {
        let mut line = p.line;
        loop {
            let ws = self.window_start(line);
            let mut start = self.first_start(ws);
            let mut best = None;
            while start < p {
                best = Some(start);
                let at = self.at(start);
                if !at.has_next || at.next <= start {
                    break;
                }
                start = at.next;
            }
            if best.is_some() {
                return best;
            }
            if ws == 0 {
                return None;
            }
            line = ws - 1;
        }
    }

    /// The start of the first sentence on line `l` or after it.
    fn find_next_start(&self, mut l: usize) -> (Position, bool) {
        let lines = self.b.line_count();
        while l < lines {
            let t = self.b.line(l);
            if t.is_empty() {
                return (Position::new(l, 0), true);
            }
            let k = first_non_blank_index(&t);
            if k < t.len() {
                return (Position::new(l, k), true);
            }
            l += 1;
        }
        (
            Position::new(lines - 1, self.b.line(lines - 1).len()),
            false,
        )
    }
}

/// A sentence, or the blanks between two (a gap).
#[derive(Debug, Clone, Copy)]
struct SentenceItem {
    from: Position,
    /// exclusive
    to: Position,
    gap: bool,
}

/// The items of sentence_items() as they are found, and the caret's among them.
struct ItemList {
    cursor: Position,
    items: Vec<SentenceItem>,
    at: Option<usize>,
}

impl ItemList {
    /// The sentence [start, end) (none when empty); `last`: no sentence after it.
    fn add_sentence(&mut self, start: Position, end: Position, last: bool) {
        if end == start {
            return;
        }
        self.items.push(SentenceItem {
            from: start,
            to: end,
            gap: false,
        });
        if self.at.is_none() && (self.cursor < end || last) {
            self.at = Some(self.items.len() - 1);
        }
    }

    fn add_gap(&mut self, from: Position, to: Position) {
        if to <= from {
            return;
        }
        self.items.push(SentenceItem {
            from,
            to,
            gap: true,
        });
        if self.at.is_none() && self.cursor < to {
            self.at = Some(self.items.len() - 1);
        }
    }

    fn has_after_caret(&self, after: isize) -> bool {
        self.at
            .is_some_and(|at| self.items.len() as isize - at as isize >= after)
    }
}

/// Where the blanks after a sentence ending at `end` end: the next sentence's start (`next`), the
/// line break and indentation included — not the break before an empty line.
fn gap_end(b: &dyn Buffer, end: Position, next: Position, has_next: bool) -> Position {
    if has_next && next.column == 0 && b.line(next.line).is_empty() {
        return Position::new(end.line, b.line(end.line).len());
    }
    next
}

/// The sentences and the gaps between them from the window of `first_line` on, up to the item
/// with `cursor` (`at`; the last one when the caret is past them) and `after` more.
fn sentence_items(
    b: &dyn Buffer,
    sentences: &Sentences<'_>,
    first_line: usize,
    cursor: Position,
    after: isize,
) -> (Vec<SentenceItem>, isize) {
    let mut list = ItemList {
        cursor,
        items: Vec::new(),
        at: None,
    };
    let mut start = sentences.first_start(sentences.window_start(first_line));
    if cursor < start {
        list.add_gap(Position::new(start.line, 0), start);
    }
    loop {
        let at = sentences.at(start);
        list.add_sentence(start, at.end, !at.has_next);
        if at.end != start {
            list.add_gap(at.end, gap_end(b, at.end, at.next, at.has_next));
        }
        if list.has_after_caret(after) || !at.has_next || at.next <= start {
            break;
        }
        start = at.next;
    }
    let at = list
        .at
        .map_or(list.items.len() as isize - 1, |a| a as isize);
    (list.items, at)
}

/// sentence_items() from as many windows back as give `before` items before the caret (or the
/// buffer's start).
fn sentence_items_back(
    b: &dyn Buffer,
    sentences: &Sentences<'_>,
    cursor: Position,
    before: isize,
    after: isize,
) -> (Vec<SentenceItem>, isize) {
    let mut first_line = cursor.line;
    let (mut items, mut at) = sentence_items(b, sentences, first_line, cursor, after);
    while at < before && sentences.window_start(first_line) > 0 {
        first_line = sentences.window_start(first_line) - 1;
        (items, at) = sentence_items(b, sentences, first_line, cursor, after);
    }
    (items, at)
}

/// The last item `as` takes from `at`: `n` sentences — each with the blanks after it
/// (`with_blanks`: from a sentence), or the blanks and the sentence after them (from blanks).
fn as_last_item(items: &[SentenceItem], at: usize, n: usize, with_blanks: bool) -> usize {
    let mut last = at;
    let mut pos = at;
    let mut taken = 0;
    while pos < items.len() && taken < n {
        last = pos;
        if !items[pos].gap {
            taken += 1;
            if with_blanks && pos + 1 < items.len() && items[pos + 1].gap {
                pos += 1;
                last = pos;
            }
        }
        pos += 1;
    }
    last
}

/// The column the blanks before `column` of `line` start at; `column` when they are its
/// indentation (or none).
fn blanks_before(line: &str, column: usize) -> usize {
    let mut c = column.min(line.len());
    while c > 0 && is_blank(line.as_bytes()[c - 1]) {
        c -= 1;
    }
    if c > 0 { c } else { column }
}

/// A gap of nothing but a line break (a sentence ends its line, the next one starts the next): no
/// item of its own for a growing selection, as in Vim.
fn line_break_only(b: &dyn Buffer, item: &SentenceItem) -> bool {
    item.gap && item.from.column >= b.line(item.from.line).len()
}

/// The first item a growing selection takes: the caret's one, or the next (back: the previous)
/// when the caret stands on its last (first) character.
fn first_taken(
    b: &dyn Buffer,
    items: &[SentenceItem],
    at: isize,
    cursor: Position,
    after_cursor: Position,
    forward: bool,
) -> isize {
    if at < 0 {
        return at;
    }
    let item = &items[at as usize];
    if forward {
        return if line_break_only(b, item) || after_cursor >= item.to {
            at + 1
        } else {
            at
        };
    }
    if item.from < cursor { at } else { at - 1 }
}

/// The last of `take` items from `first` on (`step` -1: back), line breaks alone skipped; -1 none.
fn last_taken(
    b: &dyn Buffer,
    items: &[SentenceItem],
    first: isize,
    take: usize,
    step: isize,
) -> isize {
    let mut last = -1;
    let mut i = first;
    let mut taken = 0;
    while i >= 0 && (i as usize) < items.len() && taken < take {
        if !line_break_only(b, &items[i as usize]) {
            last = i;
            taken += 1;
        }
        i += step;
    }
    last
}

impl Ctx<'_> {
    pub(crate) fn sentence_motion(
        &mut self,
        forward: bool,
        count: usize,
        for_operator: bool,
    ) -> Motion {
        let mut m = Motion::default();
        let cur = self.b.cursor();
        m.to = cur;
        let sentences = Sentences { b: &*self.b };
        let mut p = cur;
        let n = count.max(1);
        for k in 0..n {
            let q = if forward {
                sentences.next_start_after(p)
            } else {
                sentences.previous_start_before(p)
            };
            if let Some(q) = q {
                p = q;
                continue;
            }
            // No more sentences: the end (or the start) of the text — unless more were asked for
            // than there are (Vim's: the motion fails).
            if k < n - 1 {
                return m;
            }
            if forward {
                let last = self.last_line();
                let s = self.line_text(last);
                p = Position::new(last, s.len());
                if !for_operator && !s.is_empty() {
                    p.column = previous_boundary(&s, s.len());
                }
            } else {
                p = Position::new(0, 0);
            }
            break;
        }
        if p == cur {
            return m;
        }
        m.to = p;
        m.kind = MotionKind::Exclusive;
        m.jump = true;
        m.valid = true;
        m
    }

    pub(crate) fn sentence_object(&self, inner: bool, count: usize, cursor: Position) -> Range {
        let mut r = Range::default();
        let sentences = Sentences { b: &*self.b };
        let n = count.max(1);
        if self.line_text(cursor.line).is_empty() {
            // An empty line: the line (Vim's).
            r.from = Position::new(cursor.line, 0);
            r.to = r.from;
            r.linewise = true;
            r.valid = true;
            return r;
        }
        let (items, at) = sentence_items(
            &*self.b,
            &sentences,
            cursor.line,
            cursor,
            2 * n as isize + 2,
        );
        if items.is_empty() || at < 0 {
            return r;
        }
        let at = at as usize;
        let mut last = (at + n - 1).min(items.len() - 1);
        if !inner {
            last = as_last_item(&items, at, n, !items[at].gap);
        }
        r.from = items[at].from;
        r.to = items[last].to;
        // No blanks after it: those before it (not a line's indentation).
        if !inner && !items[at].gap && !items[last].gap {
            r.from.column = blanks_before(&self.line_text(r.from.line), r.from.column);
        }
        r.valid = true;
        r
    }

    pub(crate) fn sentence_grown(
        &self,
        inner: bool,
        count: usize,
        anchor: Position,
        cursor: Position,
    ) -> Range {
        let take = count.max(1) * if inner { 1 } else { 2 }; // "as" twice as many as "is" (Vim's)
        let forward = cursor >= anchor;
        let sentences = Sentences { b: &*self.b };
        let (items, at) = sentence_items_back(
            &*self.b,
            &sentences,
            cursor,
            if forward { -1 } else { 2 * take as isize },
            take as isize + 2,
        );
        let after_cursor = self.after_char(cursor);
        let first = first_taken(&*self.b, &items, at, cursor, after_cursor, forward);
        let last = last_taken(&*self.b, &items, first, take, if forward { 1 } else { -1 });
        let mut r = Range {
            valid: true,
            reversed: !forward,
            ..Range::default()
        };
        if forward {
            r.from = anchor;
            r.to = if last >= 0 {
                items[last as usize].to
            } else {
                after_cursor
            };
        } else {
            r.from = if last >= 0 {
                items[last as usize].from
            } else {
                cursor
            };
            r.to = self.after_char(anchor);
        }
        r
    }
}
