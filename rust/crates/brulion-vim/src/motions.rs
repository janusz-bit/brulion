//! Motions, text objects and searches. The word, paragraph and bracket motions follow Vim's own
//! algorithms (fwd_word, bck_word, end_word, bckend_word, findpar, findmatch in Vim's search.c /
//! textobject.c) over the buffer's lines, so counts, empty lines and line ends behave as in Vim.

use crate::chars::{
    char_at, char_before, char_class, column_of_units, floor_boundary, is_blank_line,
    next_boundary, next_char_start, prev_char_start, previous_boundary, units_of,
};
use crate::engine::{Ctx, Motion, MotionKind, Range, one};
use crate::keys::{BACKSPACE, DOWN, END, ENTER, HOME, LEFT, PAGE_DOWN, PAGE_UP, RIGHT, UP, ctrl};
use crate::pattern::Pattern;
use crate::{Buffer, Message, Position};

/// Walks the buffer's characters as Vim's inc() / dec() do: every character of a line, then the
/// line's end (its "NUL": column == length), then the next line.
struct Walker<'a> {
    b: &'a dyn Buffer,
    p: Position,
    text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Moved on the line.
    Line,
    /// Moved onto the line's end.
    End,
    /// To the next (previous) line.
    NextLine,
    /// At the buffer's edge.
    Edge,
}

impl<'a> Walker<'a> {
    fn new(b: &'a dyn Buffer, p: Position) -> Self {
        Self {
            b,
            p,
            text: b.line(p.line),
        }
    }

    fn inc(&mut self) -> Step {
        if self.p.column < self.text.len() {
            self.p.column = next_boundary(&self.text, self.p.column);
            return if self.p.column < self.text.len() {
                Step::Line
            } else {
                Step::End
            };
        }
        if self.p.line + 1 < self.b.line_count() {
            self.p.line += 1;
            self.p.column = 0;
            self.text = self.b.line(self.p.line);
            return Step::NextLine;
        }
        Step::Edge
    }

    fn dec(&mut self) -> Step {
        if self.p.column > 0 {
            self.p.column = previous_boundary(&self.text, self.p.column);
            return Step::Line;
        }
        if self.p.line > 0 {
            self.p.line -= 1;
            self.text = self.b.line(self.p.line);
            self.p.column = self.text.len();
            return Step::NextLine;
        }
        Step::Edge
    }

    fn cls(&self, big: bool) -> u8 {
        match char_at(&self.text, self.p.column) {
            None => 0,
            Some(c) => {
                let c = char_class(c);
                if big && c != 0 { 1 } else { c }
            }
        }
    }

    fn line_empty(&self) -> bool {
        self.text.is_empty()
    }
}

/// skip_chars(): while the class is `cls` move; true when the buffer's edge stopped it.
fn skip_chars(w: &mut Walker<'_>, cls: u8, forward: bool, big: bool) -> bool {
    while w.cls(big) == cls {
        if (if forward { w.inc() } else { w.dec() }) == Step::Edge {
            return true;
        }
    }
    false
}

/// fwd_word(): `eol` (an operator waits) stops at the end of the line on the last count.
fn forward_word(w: &mut Walker<'_>, count: usize, big: bool, eol: bool) -> bool {
    let mut count = count as isize;
    loop {
        count -= 1;
        if count < 0 {
            break;
        }
        let sclass = w.cls(big);
        let last_line = w.p.line + 1 == w.b.line_count();
        let mut i = w.inc();
        let crossed = |i: Step| matches!(i, Step::End | Step::NextLine);
        if i == Step::Edge || (crossed(i) && last_line) {
            return false; // started at the last character of the buffer
        }
        if crossed(i) && eol && count == 0 {
            return true; // started at the last character of the line
        }
        if sclass != 0 {
            while w.cls(big) == sclass {
                i = w.inc();
                if i == Step::Edge || (crossed(i) && eol && count == 0) {
                    return true;
                }
            }
        }
        while w.cls(big) == 0 {
            if w.p.column == 0 && w.line_empty() {
                break; // an empty line is a word
            }
            i = w.inc();
            if i == Step::Edge || (crossed(i) && eol && count == 0) {
                return true;
            }
        }
    }
    true
}

fn back_word(w: &mut Walker<'_>, count: usize, big: bool, mut stop: bool) -> bool {
    for _ in 0..count {
        let sclass = w.cls(big);
        if w.dec() == Step::Edge {
            return false;
        }
        let mut finished = false;
        if !stop || sclass == w.cls(big) || sclass == 0 {
            while w.cls(big) == 0 {
                if w.p.column == 0 && w.line_empty() {
                    finished = true;
                    break;
                }
                if w.dec() == Step::Edge {
                    return true;
                }
            }
            if !finished {
                let c = w.cls(big);
                if skip_chars(w, c, false, big) {
                    return true;
                }
            }
        }
        if !finished {
            w.inc();
        }
        stop = false;
    }
    true
}

fn end_word(w: &mut Walker<'_>, count: usize, big: bool, mut stop: bool, empty: bool) -> bool {
    for _ in 0..count {
        let sclass = w.cls(big);
        if w.inc() == Step::Edge {
            return false;
        }
        let mut finished = false;
        if w.cls(big) == sclass && sclass != 0 {
            if skip_chars(w, sclass, true, big) {
                return false;
            }
        } else if !stop || sclass == 0 {
            while w.cls(big) == 0 {
                if w.p.column == 0 && w.line_empty() && empty {
                    finished = true;
                    break;
                }
                if w.inc() == Step::Edge {
                    return false;
                }
            }
            if !finished {
                let c = w.cls(big);
                if skip_chars(w, c, true, big) {
                    return false;
                }
            }
        }
        if !finished {
            w.dec();
        }
        stop = false;
    }
    true
}

fn back_end_word(w: &mut Walker<'_>, count: usize, big: bool) -> bool {
    for _ in 0..count {
        let sclass = w.cls(big);
        if w.dec() == Step::Edge {
            return false;
        }
        if sclass != 0 {
            while w.cls(big) == sclass {
                if w.dec() == Step::Edge {
                    return true;
                }
            }
        }
        while w.cls(big) == 0 {
            if w.p.column == 0 && w.line_empty() {
                break;
            }
            if w.dec() == Step::Edge {
                return true;
            }
        }
    }
    true
}

fn matching_bracket(c: u8) -> Option<(u8, bool)> {
    match c {
        b'(' => Some((b')', true)),
        b'[' => Some((b']', true)),
        b'{' => Some((b'}', true)),
        b')' => Some((b'(', false)),
        b']' => Some((b'[', false)),
        b'}' => Some((b'{', false)),
        _ => None,
    }
}

/// Where the caret stands on a match at `start` of `line`: on it, or on the line's last character
/// for a match at its end ($).
fn caret_on(line: &str, start: usize) -> usize {
    if start < line.len() || start == 0 {
        start
    } else {
        previous_boundary(line, start)
    }
}

/// Where a search from `column` stops in `line`, the k-th of its round over `lines` lines (0 the
/// caret's own line: only past the caret; `lines` the same line again: only up to it); `None`:
/// not in this line.
fn search_stop(
    pattern: &Pattern,
    line: &str,
    k: usize,
    lines: usize,
    column: usize,
    forward: bool,
) -> Option<usize> {
    let caret = (k == 0).then_some(column);
    let m = if forward {
        pattern.find_after(line, caret)
    } else {
        pattern.find_last(line, caret.unwrap_or(line.len() + 1))
    }?;
    let at = caret_on(line, m.start);
    let beyond = if forward { at > column } else { at < column };
    if (k == 0 && !beyond) || (k == lines && beyond) {
        return None; // ($ on the caret's last character)
    }
    Some(at)
}

/// The message of a search that went round the end (the top, backward) to `line`.
fn wrap_notice(k: usize, line: usize, from_line: usize, forward: bool) -> Option<Message> {
    if k == 0
        || (if forward {
            line > from_line
        } else {
            line < from_line
        })
    {
        return None;
    }
    Some(if forward {
        Message::SearchHitBottom
    } else {
        Message::SearchHitTop
    })
}

/// The byte of `t` at `i` (`None` outside it).
fn byte(t: &str, i: isize) -> Option<u8> {
    if i < 0 {
        None
    } else {
        t.as_bytes().get(i as usize).copied()
    }
}

impl Ctx<'_> {
    pub(crate) fn motion(
        &mut self,
        keys: &str,
        arg: &str,
        count: usize,
        has_count: bool,
        for_operator: bool,
    ) -> Motion {
        let mut m = Motion::default();
        let cur = self.b.cursor();
        let n = count.max(1);
        m.to = cur;
        let single = one(keys);
        let last_line = self.last_line();
        let line_motion = |m: &mut Motion, line: isize| {
            m.to = Position::new(line.clamp(0, last_line as isize) as usize, 0);
            m.kind = MotionKind::Linewise;
            m.valid = true;
        };

        if keys == "h"
            || single == Some(BACKSPACE)
            || single == Some(LEFT)
            || single == Some(ctrl(b'H'))
        {
            if cur.column == 0 {
                return m; // (valid false: Vim beeps; an operator does nothing)
            }
            let mut p = cur;
            let mut i = 0;
            while i < n && p.column > 0 {
                p = self.prev_char(p);
                i += 1;
            }
            m.to = p;
            m.valid = true;
            return m;
        }
        if keys == "l" || keys == " " || single == Some(RIGHT) {
            let len = self.line_length(cur.line);
            let mut p = cur;
            for _ in 0..n {
                let next = self.after_char(p);
                if next.column >= len && !for_operator {
                    break; // the caret stays on the last character
                }
                p = next;
                if p.column >= len {
                    break;
                }
            }
            if p == cur && !(for_operator && len > 0 && cur.column < len) {
                return m;
            }
            m.to = p;
            m.valid = true;
            return m;
        }
        if keys == "j"
            || single == Some(DOWN)
            || keys == "gj"
            || single == Some(ctrl(b'N'))
            || single == Some(ctrl(b'J'))
        {
            if cur.line + n > last_line && cur.line == last_line {
                return m;
            }
            m.to = Position::new((cur.line + n).min(last_line), cur.column);
            m.kind = MotionKind::Linewise;
            m.keep_want = true;
            m.valid = true;
            return m;
        }
        if keys == "k" || single == Some(UP) || keys == "gk" || single == Some(ctrl(b'P')) {
            if cur.line == 0 {
                return m;
            }
            m.to = Position::new(cur.line.saturating_sub(n), cur.column);
            m.kind = MotionKind::Linewise;
            m.keep_want = true;
            m.valid = true;
            return m;
        }
        if keys == "+" || single == Some(ENTER) || keys == "_" || keys == "-" {
            let (line, n) = (cur.line as isize, n as isize);
            let target = match keys {
                "-" => line - n,
                "_" => line + n - 1,
                _ => line + n,
            };
            if target < 0 || target > last_line as isize {
                return m;
            }
            m.to = self.first_non_blank(target as usize);
            m.kind = MotionKind::Linewise;
            m.valid = true;
            return m;
        }
        if keys == "0" || single == Some(HOME) || keys == "g0" {
            m.to = Position::new(cur.line, 0);
            m.valid = true;
            return m;
        }
        if keys == "^" {
            m.to = self.first_non_blank(cur.line);
            m.valid = true;
            return m;
        }
        if keys == "$" || single == Some(END) || keys == "g$" {
            let line = (cur.line + n - 1).min(last_line);
            let s = self.line_text(line);
            m.to = Position::new(
                line,
                if s.is_empty() {
                    0
                } else {
                    previous_boundary(&s, s.len())
                },
            );
            m.kind = MotionKind::Inclusive;
            m.want_end = true;
            m.valid = true;
            if s.is_empty() && for_operator {
                m.kind = MotionKind::Exclusive;
            }
            return m;
        }
        if keys == "g_" {
            let line = (cur.line + n - 1).min(last_line);
            let s = self.line_text(line);
            let end = s.trim_end_matches([' ', '\t']).len();
            m.to = Position::new(
                line,
                if end == 0 {
                    0
                } else {
                    previous_boundary(&s, end)
                },
            );
            m.kind = MotionKind::Inclusive;
            m.valid = true;
            return m;
        }
        if keys == "|" {
            let s = self.line_text(cur.line);
            // (Column n in UTF-16 units, as the C++ engine counts it.)
            m.to = Position::new(
                cur.line,
                column_of_units(&s, (n - 1).min(units_of(&s).saturating_sub(1))),
            );
            m.valid = true;
            return m;
        }
        if keys == "gg" {
            line_motion(&mut m, if has_count { n as isize - 1 } else { 0 });
            m.to = self.first_non_blank(m.to.line);
            m.jump = true;
            return m;
        }
        if keys == "G" {
            line_motion(
                &mut m,
                if has_count {
                    n as isize - 1
                } else {
                    last_line as isize
                },
            );
            m.to = self.first_non_blank(m.to.line);
            m.jump = true;
            return m;
        }
        if matches!(
            keys,
            "w" | "W" | "e" | "E" | "b" | "B" | "ge" | "gE" | "ce" | "cE"
        ) {
            let big = keys.ends_with(|c: char| c.is_ascii_uppercase());
            let mut w = Walker::new(&*self.b, cur);
            let ok;
            if keys == "w" || keys == "W" {
                ok = forward_word(&mut w, n, big, for_operator);
                m.kind = MotionKind::Exclusive;
            } else if matches!(keys, "e" | "E" | "ce" | "cE") {
                // (ce: cw on a word — end_word() with `stop`: a word's last character stays.)
                ok = end_word(&mut w, n, big, keys.starts_with('c'), false);
                m.kind = MotionKind::Inclusive;
            } else if keys == "b" || keys == "B" {
                ok = back_word(&mut w, n, big, false);
                m.kind = MotionKind::Exclusive;
            } else {
                ok = back_end_word(&mut w, n, big);
                m.kind = MotionKind::Inclusive;
            }
            let mut p = w.p;
            let len = self.line_length(p.line);
            if !for_operator {
                // The caret never rests on a line's end (an empty line's column 0 is no end).
                if p.column > 0 && p.column >= len {
                    p.column = previous_boundary(&self.line_text(p.line), p.column);
                }
            } else if (keys == "w" || keys == "W") && p.column > 0 && p.column >= len && cur < p {
                // adjust_cursor(): an operator's w that stopped at the line's end takes the last
                // character, inclusive.
                p.column = previous_boundary(&self.line_text(p.line), p.column);
                m.kind = MotionKind::Inclusive;
            }
            if !ok && !for_operator && p == cur {
                return m;
            }
            m.to = p;
            m.valid = p != cur || for_operator;
            return m;
        }
        if keys == "}" || keys == "{" {
            let forward = keys == "}";
            let mut curr = cur.line as isize;
            let mut c = n;
            while c > 0 {
                let mut did_skip = false;
                let mut first = true;
                loop {
                    let empty = self.line_text(curr as usize).is_empty();
                    if !empty {
                        did_skip = true;
                    }
                    if !first && did_skip && empty {
                        break;
                    }
                    let next = curr + if forward { 1 } else { -1 };
                    if next < 0 || next > last_line as isize {
                        if c > 1 && curr == cur.line as isize {
                            return m;
                        }
                        break;
                    }
                    curr = next;
                    first = false;
                }
                c -= 1;
            }
            let curr = curr as usize;
            m.kind = MotionKind::Exclusive;
            let s = self.line_text(curr);
            if curr == last_line && forward && !s.is_empty() {
                m.to = Position::new(curr, previous_boundary(&s, s.len()));
                m.kind = MotionKind::Inclusive;
            } else {
                m.to = Position::new(curr, 0);
            }
            m.jump = true;
            m.valid = m.to != cur;
            return m;
        }
        if keys == "(" || keys == ")" {
            return self.sentence_motion(keys == ")", n, for_operator);
        }
        if keys == "H" || keys == "M" || keys == "L" {
            // The view's top, middle and bottom lines (a count: that many from the top / the
            // bottom).
            let Some((top, bottom)) = self.b.view_lines() else {
                return m;
            };
            let top = top.min(last_line);
            let bottom = bottom.clamp(top, last_line);
            let line = match keys {
                "H" => (top + n - 1).min(bottom),
                "L" => (bottom as isize - n as isize + 1).max(top as isize) as usize,
                _ => top + (bottom - top) / 2,
            };
            m.to = self.first_non_blank(line);
            m.kind = MotionKind::Linewise;
            m.jump = true;
            m.valid = true;
            return m;
        }
        if keys == "%" {
            if has_count {
                // N%: that percentage of the lines
                if n > 100 {
                    return m;
                }
                line_motion(
                    &mut m,
                    ((n * self.b.line_count()).div_ceil(100)) as isize - 1,
                );
                m.to = self.first_non_blank(m.to.line);
                m.jump = true;
                return m;
            }
            return self.percent(m);
        }
        if matches!(keys, "f" | "F" | "t" | "T" | ";" | ",") {
            return self.find_char(m, keys, arg, n);
        }
        if keys == "`" || keys == "'" {
            let p = arg.chars().next().and_then(|c| self.mark_position(c));
            let Some(p) = p else {
                self.msg_arg(Message::MarkNotSet, arg);
                return m;
            };
            if keys == "'" {
                m.to = self.first_non_blank(p.line);
                m.kind = MotionKind::Linewise;
            } else {
                m.to = Position::new(p.line, p.column.min(self.line_length(p.line)));
                m.kind = MotionKind::Exclusive;
            }
            m.jump = true;
            m.valid = true;
            return m;
        }
        if matches!(keys, "n" | "N" | "*" | "#" | "g*" | "g#") {
            return self.search_motion(m, keys, n);
        }
        if single == Some(ctrl(b'D'))
            || single == Some(ctrl(b'U'))
            || single == Some(PAGE_DOWN)
            || single == Some(PAGE_UP)
            || single == Some(ctrl(b'F'))
            || single == Some(ctrl(b'B'))
        {
            let down = single == Some(ctrl(b'D'))
                || single == Some(PAGE_DOWN)
                || single == Some(ctrl(b'F'));
            let half = single == Some(ctrl(b'D')) || single == Some(ctrl(b'U'));
            let page = self.b.page_lines();
            let step = if half { (page / 2).max(1) } else { page.max(1) } as isize;
            let target = (cur.line as isize + if down { step } else { -step })
                .clamp(0, last_line as isize) as usize;
            if target == cur.line {
                return m;
            }
            m.to = self.first_non_blank(target);
            m.kind = MotionKind::Linewise;
            m.valid = true;
            return m;
        }
        m
    }

    /// % without a count: the bracket under or after the caret and its match.
    fn percent(&mut self, mut m: Motion) -> Motion {
        let cur = self.b.cursor();
        let last_line = self.last_line();
        let s = self.line_text(cur.line);
        let mut at = cur.column;
        let mut found = None;
        while at < s.len() {
            if let Some((close, forward)) = matching_bracket(s.as_bytes()[at]) {
                found = Some((s.as_bytes()[at], close, forward));
                break;
            }
            at += 1;
        }
        let Some((open, close, forward)) = found else {
            return m;
        };
        let mut depth = 0i64;
        let mut line = cur.line;
        let mut col = at as isize;
        loop {
            let t = self.line_text(line);
            match byte(&t, col) {
                Some(c) if c == open => depth += 1,
                Some(c) if c == close => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            if forward {
                col += 1;
                if col >= t.len() as isize {
                    if line >= last_line {
                        return m;
                    }
                    line += 1;
                    col = -1;
                    let u = self.line_text(line);
                    if u.is_empty() {
                        continue;
                    }
                    col = 0;
                    // (re-check this column on the next pass)
                    match byte(&u, 0) {
                        Some(c) if c == open => depth += 1,
                        Some(c) if c == close => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            } else {
                col -= 1;
                if col < 0 {
                    loop {
                        if line == 0 {
                            return m;
                        }
                        line -= 1;
                        if !self.line_text(line).is_empty() {
                            break;
                        }
                    }
                    let u = self.line_text(line);
                    col = u.len() as isize - 1;
                    match byte(&u, col) {
                        Some(c) if c == open => depth += 1,
                        Some(c) if c == close => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        m.to = Position::new(line, col.max(0) as usize);
        m.kind = MotionKind::Inclusive;
        m.jump = true;
        m.valid = true;
        m
    }

    /// f F t T ; , on the caret's line.
    fn find_char(&mut self, mut m: Motion, keys: &str, arg: &str, n: usize) -> Motion {
        let cur = self.b.cursor();
        let mut kind = keys.chars().next().unwrap_or('f');
        let mut target = arg.to_owned();
        if kind == ';' || kind == ',' {
            let Some(last) = self.s.last_find else {
                return m;
            };
            kind = last;
            target = self.s.last_find_char.clone();
            if keys == "," {
                kind = match kind {
                    'f' => 'F',
                    'F' => 'f',
                    't' => 'T',
                    _ => 't',
                };
            }
        } else {
            self.s.last_find = Some(kind);
            self.s.last_find_char = arg.to_owned();
        }
        if target.is_empty() {
            return m;
        }
        let s = self.line_text(cur.line);
        let forward = kind == 'f' || kind == 't';
        let till = kind == 't' || kind == 'T';
        let mut at = cur.column as isize;
        for i in 0..n {
            let mut from = at;
            // ; after t / T: Vim (cpo without ';') skips the character right next to the caret.
            // (The C++ steps one UTF-16 unit: from a character outside the BMP that is the middle
            // of its pair, and the search then starts right after that character — as a byte
            // inside it does here.)
            if till && (keys == ";" || keys == ",") && i == 0 {
                let astral = |c: Option<char>| c.is_some_and(|c| c.len_utf16() == 2);
                from = if forward {
                    if astral(char_at(&s, at as usize)) {
                        at + 1
                    } else {
                        next_char_start(&s, at as usize) as isize
                    }
                } else if at > 0 {
                    if astral(char_before(&s, at as usize)) {
                        at - 1
                    } else {
                        prev_char_start(&s, at as usize) as isize
                    }
                } else {
                    -1
                };
            }
            let found = if forward {
                let start = next_boundary(&s, from as usize);
                s[start..].find(&target).map(|f| (start + f) as isize)
            } else if from <= 0 {
                None
            } else {
                let start = previous_boundary(&s, from as usize);
                let end = (start + target.len()).min(s.len());
                s[..floor_boundary(&s, end)]
                    .rfind(&target)
                    .map(|f| f as isize)
            };
            match found {
                Some(f) if forward || f < from => at = f,
                _ => return m,
            }
        }
        let mut at = at as usize;
        if till {
            at = if forward {
                previous_boundary(&s, at)
            } else {
                next_boundary(&s, at)
            };
        }
        m.to = Position::new(cur.line, at);
        m.kind = if forward {
            MotionKind::Inclusive
        } else {
            MotionKind::Exclusive
        };
        m.valid = true;
        m
    }

    /// n N * # g* g#.
    fn search_motion(&mut self, mut m: Motion, keys: &str, n: usize) -> Motion {
        let cur = self.b.cursor();
        let mut pattern = self.s.last_search.clone();
        let mut forward = self.s.last_search_forward;
        if matches!(keys, "*" | "#" | "g*" | "g#") {
            // The word under (or after) the caret.
            let s = self.line_text(cur.line);
            let is_word = |i: usize| char_at(&s, i).is_some_and(|c| char_class(c) == 2);
            let mut start = cur.column;
            while start < s.len() && !is_word(start) {
                start = next_char_start(&s, start);
            }
            if start >= s.len() {
                return m;
            }
            let mut end = start;
            while end < s.len() && is_word(end) {
                end = next_char_start(&s, end);
            }
            while start > 0 && char_before(&s, start).is_some_and(|c| char_class(c) == 2) {
                start = prev_char_start(&s, start);
            }
            // A word has no character a pattern reads (is_word_character()).
            pattern = s[start..end].to_owned();
            if keys.len() == 1 {
                pattern = format!("\\<{pattern}\\>");
            }
            forward = keys == "*" || keys == "g*";
            self.s.last_search = pattern.clone();
            self.s.last_search_forward = forward;
            self.s.search_history.retain(|h| *h != pattern);
            self.s.search_history.push(pattern.clone());
            self.b.set_cursor(Position::new(cur.line, start)); // a match in the word itself is no move
        } else if keys == "N" {
            forward = !forward;
        }
        if pattern.is_empty() {
            return m;
        }
        let mut p = self.b.cursor();
        for _ in 0..n {
            match self.search_from(p, &pattern, forward, true) {
                Some(q) => p = q,
                None => {
                    self.b.set_cursor(cur);
                    return m;
                }
            }
        }
        m.to = p;
        m.kind = MotionKind::Exclusive;
        m.jump = true;
        m.valid = true;
        m
    }

    // --- Text objects ----------------------------------------------------------------------------

    pub(crate) fn text_object(
        &self,
        keys: &str,
        count: usize,
        anchor: Position,
        cursor: Position,
        visual: bool,
    ) -> Range {
        let mut r = Range::default();
        let n = count.max(1);
        let k: Vec<char> = keys.chars().collect();
        if k.len() != 2 {
            return r;
        }
        let inner = k[0] == 'i';
        let what = k[1];
        let s = self.line_text(cursor.line);
        if what == 's' {
            return if visual && anchor != cursor {
                self.sentence_grown(inner, count, anchor, cursor)
            } else {
                self.sentence_object(inner, count, cursor)
            };
        }

        if what == 'w' || what == 'W' {
            let big = what == 'W';
            if s.is_empty() {
                r.from = Position::new(cursor.line, 0);
                r.to = r.from;
                r.valid = true;
                return r;
            }
            let cls = |i: usize| {
                let c = char_at(&s, i).map_or(0, char_class);
                if big && c != 0 { 1 } else { c }
            };
            let col = cursor.column.min(prev_char_start(&s, s.len()));
            let col = floor_boundary(&s, col);
            // The run of one class around the caret.
            let run_start = |mut i: usize| {
                let c = cls(i);
                while i > 0 && cls(prev_char_start(&s, i)) == c {
                    i = prev_char_start(&s, i);
                }
                i
            };
            let run_end = |mut i: usize| {
                // exclusive
                let c = cls(i);
                while i < s.len() && cls(i) == c {
                    i = next_char_start(&s, i);
                }
                i
            };
            let mut start = run_start(col);
            let mut end = run_end(col);
            if inner {
                let mut k = 1;
                while k < n && end < s.len() {
                    end = run_end(end);
                    k += 1;
                }
            } else {
                let on_blank = cls(col) == 0;
                if on_blank {
                    // White space and the word after it.
                    if end < s.len() {
                        end = run_end(end);
                    }
                    let mut k = 1;
                    while k < n && end < s.len() {
                        end = run_end(end);
                        if end < s.len() {
                            end = run_end(end);
                        }
                        k += 1;
                    }
                } else {
                    let mut k = 1;
                    while k < n && end < s.len() {
                        if cls(end) == 0 {
                            end = run_end(end);
                        }
                        if end < s.len() {
                            end = run_end(end);
                        }
                        k += 1;
                    }
                    if end < s.len() && cls(end) == 0 {
                        end = run_end(end); // the white space after it
                    } else if start > 0 && cls(prev_char_start(&s, start)) == 0 {
                        // None after it: the white space before it (not the line's indentation).
                        let ws = run_start(prev_char_start(&s, start));
                        if ws > 0 {
                            start = ws;
                        }
                    }
                }
            }
            r.from = Position::new(cursor.line, start);
            r.to = Position::new(cursor.line, end);
            r.valid = true;
            return r;
        }
        if what == 'p' {
            let last_line = self.last_line();
            let mut first = cursor.line;
            let blank = is_blank_line(&self.line_text(first));
            while first > 0 && is_blank_line(&self.line_text(first - 1)) == blank {
                first -= 1;
            }
            let mut last = cursor.line;
            for k in 0..n {
                if k > 0 {
                    if last >= last_line {
                        break;
                    }
                    last += 1;
                }
                let kind = is_blank_line(&self.line_text(last));
                while last < last_line && is_blank_line(&self.line_text(last + 1)) == kind {
                    last += 1;
                }
                if !inner && k == n - 1 && !kind {
                    // ap: the blank lines after it, or else those before it.
                    if last < last_line && is_blank_line(&self.line_text(last + 1)) {
                        last += 1;
                        while last < last_line && is_blank_line(&self.line_text(last + 1)) {
                            last += 1;
                        }
                    } else {
                        while first > 0 && is_blank_line(&self.line_text(first - 1)) {
                            first -= 1;
                        }
                    }
                } else if !inner && k == n - 1 && kind && last < last_line {
                    last += 1;
                    while last < last_line && !is_blank_line(&self.line_text(last + 1)) {
                        last += 1;
                    }
                }
            }
            r.from = Position::new(first, 0);
            r.to = Position::new(last, 0);
            r.linewise = true;
            r.valid = true;
            return r;
        }
        if what == '"' || what == '\'' || what == '`' {
            // Quotes pair up from the line's start (Vim's way); the caret in one, or the first
            // pair after it.
            let bytes = s.as_bytes();
            let quote = what as u8;
            let mut quotes = Vec::new();
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    quotes.push(i);
                }
                i += 1;
            }
            let mut pair = None;
            let mut i = 0;
            while i + 1 < quotes.len() {
                if (cursor.column >= quotes[i] && cursor.column <= quotes[i + 1])
                    || quotes[i] > cursor.column
                {
                    pair = Some((quotes[i], quotes[i + 1]));
                    break;
                }
                i += 2;
            }
            let Some((open, close)) = pair else {
                return r;
            };
            if inner {
                r.from = Position::new(cursor.line, open + 1);
                r.to = Position::new(cursor.line, close);
            } else {
                let blank = |c: u8| c == b' ' || c == b'\t';
                let (mut from, mut to) = (open, close + 1);
                if to < bytes.len() && blank(bytes[to]) {
                    while to < bytes.len() && blank(bytes[to]) {
                        to += 1;
                    }
                } else {
                    while from > 0 && blank(bytes[from - 1]) {
                        from -= 1;
                    }
                }
                r.from = Position::new(cursor.line, from);
                r.to = Position::new(cursor.line, to);
            }
            r.valid = true;
            return r;
        }
        let (open, close) = match what {
            '(' | ')' | 'b' => (b'(', b')'),
            '[' | ']' => (b'[', b']'),
            '{' | '}' | 'B' => (b'{', b'}'),
            '<' | '>' => (b'<', b'>'),
            _ => return r,
        };
        let Some(open_at) = self.unmatched_open(cursor, open, close, n) else {
            return r;
        };
        let Some(close_at) = self.matching_close(open_at, open, close) else {
            return r;
        };
        if inner {
            r.from = Position::new(open_at.line, open_at.column + 1);
            r.to = close_at;
            // "{\n…\n}": the inner lines whole (Vim: the text between the line breaks).
            if r.from.column >= self.line_length(open_at.line) && open_at.line < close_at.line {
                let last = self.line_text(close_at.line);
                if is_blank_line(&last[..close_at.column.min(last.len())])
                    && open_at.line + 1 < close_at.line
                {
                    r.from = Position::new(open_at.line + 1, 0);
                    r.to = Position::new(close_at.line - 1, 0);
                    r.linewise = true;
                    r.valid = true;
                    return r;
                }
            }
        } else {
            r.from = open_at;
            r.to = Position::new(close_at.line, close_at.column + 1);
        }
        r.valid = true;
        r
    }

    /// The n-th unmatched opening bracket before the caret (the caret on one counts, the caret on
    /// a closing one belongs to its pair).
    fn unmatched_open(&self, cursor: Position, open: u8, close: u8, n: usize) -> Option<Position> {
        let mut line = cursor.line;
        let mut col = cursor.column as isize;
        let mut t = self.line_text(line);
        let mut found = 0;
        let mut depth = 0;
        let back = |line: &mut usize, col: &mut isize, t: &mut String| -> bool {
            loop {
                *col -= 1;
                if *col >= 0 {
                    return true;
                }
                if *line == 0 {
                    return false;
                }
                *line -= 1;
                *t = self.line_text(*line);
                *col = t.len() as isize;
            }
        };
        let mut more = true;
        match byte(&t, col) {
            Some(c) if c == open => {
                found += 1;
                if found == n {
                    return Some(Position::new(line, col as usize));
                }
                more = back(&mut line, &mut col, &mut t);
            }
            Some(c) if c == close => more = back(&mut line, &mut col, &mut t),
            None => more = back(&mut line, &mut col, &mut t),
            _ => {}
        }
        while more {
            match byte(&t, col) {
                Some(c) if c == close => depth += 1,
                Some(c) if c == open => {
                    if depth == 0 {
                        found += 1;
                        if found == n {
                            return Some(Position::new(line, col as usize));
                        }
                    } else {
                        depth -= 1;
                    }
                }
                _ => {}
            }
            more = back(&mut line, &mut col, &mut t);
        }
        None
    }

    /// The bracket that closes the one at `open_at`.
    fn matching_close(&self, open_at: Position, open: u8, close: u8) -> Option<Position> {
        let last_line = self.last_line();
        let mut line = open_at.line;
        let mut col = open_at.column;
        let mut depth = 0;
        let mut t = self.line_text(line);
        loop {
            match t.as_bytes().get(col).copied() {
                Some(c) if c == open => depth += 1,
                Some(c) if c == close => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(Position::new(line, col));
                    }
                }
                _ => {}
            }
            col += 1;
            if col >= t.len() {
                if line >= last_line {
                    return None;
                }
                line += 1;
                t = self.line_text(line);
                col = 0;
                if t.is_empty() {
                    continue;
                }
                match t.as_bytes()[0] {
                    c if c == open => depth += 1,
                    c if c == close => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(Position::new(line, 0));
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    // --- Searching -------------------------------------------------------------------------------

    /// `pattern` compiled; `None` with Message::InvalidPattern.
    pub(crate) fn compiled_pattern(&mut self, pattern: &str) -> Option<Pattern> {
        match Pattern::compile(pattern) {
            Ok(p) => Some(p),
            Err(why) => {
                self.msg_arg(Message::InvalidPattern, &why);
                None
            }
        }
    }

    /// The next (previous) match of `pattern` from `from`, wrapping around; `None` with a message
    /// (not found, an invalid pattern) when there is none.
    pub(crate) fn search_from(
        &mut self,
        from: Position,
        pattern: &str,
        forward: bool,
        wrap_messages: bool,
    ) -> Option<Position> {
        let compiled = self.compiled_pattern(pattern)?;
        let lines = self.b.line_count();
        // The caret's own line first (after / before it), then the others round to it again.
        for k in 0..=lines {
            let line = if forward {
                (from.line + k) % lines
            } else {
                (from.line + lines * 2 - k % lines) % lines
            };
            let Some(at) = search_stop(
                &compiled,
                &self.line_text(line),
                k,
                lines,
                from.column,
                forward,
            ) else {
                continue;
            };
            if let Some(notice) = wrap_notice(k, line, from.line, forward)
                && wrap_messages
            {
                self.msg(notice);
            }
            return Some(Position::new(line, at));
        }
        self.msg_arg(Message::PatternNotFound, pattern);
        None
    }
}

impl Ctx<'_> {
    /// A text object typed in visual mode: with more than a character selected it grows the
    /// selection, as Vim's do (`vawaw`, `va(a(`, `vipip`, `vi"i"`); otherwise the object itself.
    pub(crate) fn text_object_grown(
        &self,
        keys: &str,
        count: usize,
        anchor: Position,
        cursor: Position,
    ) -> Range {
        let k: Vec<char> = keys.chars().collect();
        let fresh = || self.text_object(keys, count, anchor, cursor, true);
        if k.len() != 2
            || anchor == cursor
            || self.clamp_normal(anchor) == self.clamp_normal(cursor)
        {
            return fresh();
        }
        let forward = cursor > anchor;
        let (start, end) = if forward {
            (anchor, cursor)
        } else {
            (cursor, anchor)
        };
        let after_end = self.after_char(end);
        match k[1] {
            'w' | 'W' => {
                // The next words after the caret (before it, grown backward).
                let next = if forward {
                    if after_end.column < self.line_length(end.line) {
                        after_end
                    } else if end.line < self.last_line() {
                        Position::new(end.line + 1, 0)
                    } else {
                        return fresh();
                    }
                } else if start.column > 0 {
                    self.prev_char(start)
                } else if start.line > 0 {
                    let line = start.line - 1;
                    self.prev_char(Position::new(line, self.line_length(line)))
                } else {
                    return fresh();
                };
                let r = self.text_object(keys, count, next, next, false);
                self.grown(r, forward, anchor)
            }
            'p' => {
                if anchor.line == cursor.line {
                    return fresh();
                }
                let next = if forward {
                    if end.line >= self.last_line() {
                        return fresh();
                    }
                    end.line + 1
                } else {
                    if start.line == 0 {
                        return fresh();
                    }
                    start.line - 1
                };
                let at = Position::new(next, 0);
                let mut r = self.text_object(keys, count, at, at, false);
                if !r.valid {
                    return r;
                }
                if forward {
                    r.from = Position::new(anchor.line, 0);
                } else {
                    r.to = Position::new(anchor.line, 0);
                    r.reversed = true;
                }
                r
            }
            '"' | '\'' | '`' => {
                // After vi" another i" takes the quotes too (not the blanks a" would).
                let mut r = fresh();
                if r.valid
                    && k[0] == 'i'
                    && r.from.line == start.line
                    && r.from <= start
                    && after_end <= r.to
                    && r.from.column > 0
                {
                    r.from.column -= 1;
                    r.to.column += 1;
                }
                r
            }
            '(' | ')' | 'b' | '[' | ']' | '{' | '}' | 'B' | '<' | '>' => {
                // The innermost block bigger than the selection.
                let mut n = count.max(1);
                loop {
                    let r = self.text_object(keys, n, start, start, false);
                    if !r.valid {
                        return r;
                    }
                    let to = if r.linewise {
                        Position::new(r.to.line, self.line_length(r.to.line))
                    } else {
                        r.to
                    };
                    if r.from <= start && after_end <= to && (r.from, to) != (start, after_end) {
                        return r;
                    }
                    n += 1;
                }
            }
            _ => fresh(),
        }
    }

    /// `r` (an object after the selection, or before it) joined to the selection from `anchor`.
    fn grown(&self, mut r: Range, forward: bool, anchor: Position) -> Range {
        if !r.valid {
            return r;
        }
        if forward {
            r.from = anchor;
        } else {
            r.to = self.after_char(anchor);
            r.reversed = true;
        }
        r
    }
}
