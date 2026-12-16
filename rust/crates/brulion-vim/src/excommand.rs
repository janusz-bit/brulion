//! The command line: typing a `:` command or a `/` `?` search, and running it — :w :q :wq :x, a
//! line number, :[range]s/old/new/[flags], :d :y :> :< :j over a range, :[range]g/pattern/command
//! and :v, :[range]normal keys, :noh, :u, :red, :&.

use crate::chars::{char_class, is_letter_or_number, next_boundary, previous_boundary};
use crate::engine::{Ctx, Motion, MotionKind, Range};
use crate::keys::{BACKSPACE, DELETE, DOWN, ENTER, ESC, UP, ctrl, is_special, keys_from_notation};
use crate::pattern::{Match, Pattern};
use crate::{Anchor, Message, Mode, Position, Shared};

fn skip_blanks(s: &[char], i: &mut usize) {
    while *i < s.len() && (s[*i] == ' ' || s[*i] == '\t') {
        *i += 1;
    }
}

fn read_number(s: &[char], i: &mut usize) -> usize {
    let mut n = 0usize;
    while *i < s.len() && s[*i].is_ascii_digit() {
        n = 9_999_999.min(n * 10 + (s[*i] as usize - '0' as usize));
        *i += 1;
    }
    n
}

/// The part of `s` from `i` up to the next `delimiter` not escaped by a backslash; `i` after the
/// delimiter (or at the end). Escapes stay as they are (the callers read them).
fn until_delimiter(s: &[char], i: &mut usize, delimiter: char) -> String {
    let mut out = String::new();
    while *i < s.len() {
        if s[*i] == '\\' && *i + 1 < s.len() {
            out.push(s[*i]);
            out.push(s[*i + 1]);
            *i += 2;
            continue;
        }
        if s[*i] == delimiter {
            *i += 1;
            return out;
        }
        out.push(s[*i]);
        *i += 1;
    }
    out
}

/// The pattern between two `delimiter`s as [`Pattern`] reads it — Vim's skip_regexp(): between
/// ?…? a `\?` is a `?`; every other escape stays as it is.
fn pattern_of(s: &str, delimiter: char) -> String {
    if delimiter != '?' {
        return s.to_owned();
    }
    let c: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '\\' && i + 1 < c.len() {
            if c[i + 1] != '?' {
                out.push(c[i]);
            }
            i += 1;
            out.push(c[i]);
            i += 1;
            continue;
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// An escape of the replacement: \0–\9 the match and its groups, \r and \n a line break, \t a
/// tab, \x x (\& \\).
fn escaped_replacement(e: char, m: &Match, line: &str) -> String {
    if let Some(d) = e.to_digit(10) {
        return m.text(line, d as usize).to_owned();
    }
    match e {
        'r' | 'n' => "\n".into(),
        't' => "\t".into(),
        _ => e.to_string(),
    }
}

/// A replacement's text as it is built, with Vim's case escapes: \u \l the next character, \U \L
/// every one until \E or \e (a \u or \l before them wins for its character).
#[derive(Default)]
struct ReplacementText {
    text: String,
    /// u or l
    next: Option<char>,
    /// U or L
    all: Option<char>,
}

impl ReplacementText {
    /// Takes `e` after a backslash when it is one of them.
    fn case_escape(&mut self, e: char) -> bool {
        match e {
            'u' | 'l' => self.next = Some(e),
            'U' | 'L' => self.all = Some(e),
            'E' | 'e' => self.all = None,
            _ => return false,
        }
        true
    }

    fn add(&mut self, piece: &str) {
        let mut i = 0;
        while i < piece.len() {
            let next = next_boundary(piece, i);
            let how = self.next.or(self.all.map(|a| a.to_ascii_lowercase()));
            let c = &piece[i..next];
            match how {
                Some('u') => self.text.push_str(&c.to_uppercase()),
                Some('l') => self.text.push_str(&c.to_lowercase()),
                _ => self.text.push_str(c),
            }
            self.next = None;
            i = next;
        }
    }
}

/// The replacement for one match of `line`: & is the match, the rest escaped_replacement()'s.
fn replacement_for(rep: &str, m: &Match, line: &str) -> String {
    let r: Vec<char> = rep.chars().collect();
    let mut out = ReplacementText::default();
    let mut i = 0;
    while i < r.len() {
        if r[i] == '&' {
            out.add(m.text(line, 0));
        } else if r[i] != '\\' || i + 1 >= r.len() {
            out.add(&r[i].to_string());
        } else {
            i += 1;
            let e = r[i];
            if !out.case_escape(e) {
                out.add(&escaped_replacement(e, m, line));
            }
        }
        i += 1;
    }
    out.text
}

/// A replacement's ~ is the last one (Vim's: before anything else is read); \~ stays a ~.
fn with_last_replacement(rep: &str, last: &str) -> String {
    let r: Vec<char> = rep.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < r.len() {
        if r[i] == '~' {
            out.push_str(last);
        } else if r[i] == '\\' && i + 1 < r.len() {
            out.push(r[i]);
            out.push(r[i + 1]);
            i += 1;
        } else {
            out.push(r[i]);
        }
        i += 1;
    }
    out
}

/// Where :s looks for the match after `m`: where it ended, a character on for an empty one.
fn after_match(line: &str, m: &Match) -> usize {
    if m.start == m.end {
        next_boundary(line, m.end)
    } else {
        m.end
    }
}

/// The matches :s replaces in `line` (all of them with `global`), as Vim takes them: after an
/// empty match the search goes on a character later, an empty match where the last one ended is
/// none, and nothing more is looked for at the line's end (`x*` in "abc": before a, b and c).
fn substitute_matches(pattern: &Pattern, line: &str, global: bool) -> Vec<Match> {
    let mut found: Vec<Match> = Vec::new();
    let mut m = pattern.find(line, 0);
    if let Some(first) = m {
        found.push(first);
    }
    if !global {
        return found;
    }
    while let Some(prev) = m {
        let from = after_match(line, &prev);
        if from >= line.len() {
            break;
        }
        m = pattern.find(line, from);
        if let Some(next) = m
            && (next.start != next.end || found.last().is_none_or(|l| next.start != l.end))
        {
            found.push(next);
        }
    }
    found
}

/// The part of `line` from its first match to its last one's end, the matches replaced.
fn replaced_part(line: &str, matches: &[Match], replacement: &str) -> String {
    let mut changed = String::new();
    let mut pos = matches[0].start;
    for m in matches {
        changed.push_str(&line[pos.min(m.start)..m.start]);
        changed.push_str(&replacement_for(replacement, m, line));
        pos = m.end;
    }
    changed
}

/// A character that can delimit a pattern (:s/…/, :g#…#): not a letter, a digit, a blank, " or |.
fn is_delimiter(c: char) -> bool {
    !(is_letter_or_number(c) || c == ' ' || c == '"' || c == '|')
}

struct PatternCommand {
    pattern: String,
    /// After the pattern's closing delimiter.
    rest: String,
}

/// `/pattern/rest` with any delimiter (an empty pattern: `last_search`, Vim's), nothing at all the
/// last search; `None`: `args` starts with no delimiter.
fn pattern_command_of(args: &str, last_search: &str) -> Option<PatternCommand> {
    let a: Vec<char> = args.chars().collect();
    let Some(&d) = a.first() else {
        return Some(PatternCommand {
            pattern: last_search.to_owned(),
            rest: String::new(),
        });
    };
    if !is_delimiter(d) {
        return None;
    }
    let mut i = 1;
    let pattern = pattern_of(&until_delimiter(&a, &mut i, d), d);
    let rest: String = a[i..].iter().collect();
    Some(PatternCommand {
        pattern: if pattern.is_empty() {
            last_search.to_owned()
        } else {
            pattern
        },
        rest,
    })
}

struct SubstituteCommand {
    pattern: String,
    replacement: String,
    flags: String,
}

/// :s's flags with a leading `&` (Vim's "keep the flags") as the last :s's; the result is
/// the new last flags.
fn flags_kept(flags: &str, shared: &mut Shared) -> String {
    let flags = match flags.strip_prefix('&') {
        Some(rest) => format!("{}{rest}", shared.last_substitute_flags),
        None => flags.to_owned(),
    };
    shared.last_substitute_flags = flags.clone();
    flags
}

/// :s's arguments: /pattern/replacement/flags, or only flags (`:s`, `:s g`, `&`) for the last
/// ones. A new pattern and replacement become the last ones.
fn substitute_command_of(args: &str, shared: &mut Shared) -> SubstituteCommand {
    let d = args.chars().next();
    let Some(d) = d.filter(|&d| is_delimiter(d)) else {
        let flags = flags_kept(args.trim(), shared);
        return SubstituteCommand {
            pattern: shared.last_substitute.clone(),
            replacement: shared.last_replacement.clone(),
            flags,
        };
    };
    let Some(p) = pattern_command_of(args, &shared.last_search) else {
        return SubstituteCommand {
            pattern: String::new(),
            replacement: String::new(),
            flags: String::new(),
        };
    };
    let rest: Vec<char> = p.rest.chars().collect();
    let mut i = 0;
    let replacement =
        with_last_replacement(&until_delimiter(&rest, &mut i, d), &shared.last_replacement);
    let flags: String = rest[i..].iter().collect();
    let flags = flags_kept(flags.trim(), shared);
    shared.last_substitute = p.pattern.clone();
    shared.last_replacement = replacement.clone();
    SubstituteCommand {
        pattern: p.pattern,
        replacement,
        flags,
    }
}

#[derive(Default)]
struct SubstituteFlags {
    global: bool,
    count_only: bool,
    /// \c (i) or \C (I) before the pattern
    case_prefix: &'static str,
}

/// :s's flags: g (every match; twice: none), i / I (ignore / match case), n (count only); the
/// rest (c e &, a count) do nothing (no confirmation: every match is replaced).
fn substitute_flags(flags: &str) -> SubstituteFlags {
    let mut how = SubstituteFlags::default();
    for f in flags.chars() {
        match f {
            'g' => how.global = !how.global,
            'i' => how.case_prefix = "\\c",
            'I' => how.case_prefix = "\\C",
            'n' => how.count_only = true,
            _ => {}
        }
    }
    how
}

/// What :s did to lines `first`–`last` (from the last one up: a line break put in moves only the
/// lines below it).
#[derive(Default)]
struct Substitution {
    count: usize,
    lines: usize,
    /// The last line changed.
    last_line: Option<usize>,
    /// Line breaks put in at or above it.
    added_lines: usize,
}

impl Ctx<'_> {
    // --- Typing the command line -----------------------------------------------------------------

    fn history(&mut self, ty: Option<char>) -> &mut Vec<String> {
        if ty == Some(':') {
            &mut self.s.command_history
        } else {
            &mut self.s.search_history
        }
    }

    pub(crate) fn feed_command_line(&mut self, t: char) -> bool {
        let ty = self.cmd_type;
        if t == ESC {
            self.cancel_command_line();
            return true;
        }
        if t == ENTER {
            let text = std::mem::take(&mut self.e.cmd_text);
            self.e.cmd_type = None;
            if !text.is_empty() {
                let history = self.history(ty);
                history.retain(|h| *h != text);
                history.push(text.clone());
                while history.len() > 50 {
                    history.remove(0);
                }
            }
            self.run_command_line(ty.unwrap_or(':'), &text);
            self.e.cmd_operator = false;
            self.e.cmd_from_visual = false;
            return true;
        }
        if t == BACKSPACE || t == ctrl(b'H') {
            if self.cmd_text.is_empty() {
                self.cancel_command_line();
                return true;
            }
            let end = previous_boundary(&self.cmd_text, self.cmd_text.len());
            self.e.cmd_text.truncate(end);
            return true;
        }
        if t == ctrl(b'U') {
            self.e.cmd_text.clear();
            return true;
        }
        if t == ctrl(b'W') {
            let text = &self.cmd_text;
            let trimmed = text.trim_end_matches(' ');
            let cls = trimmed.chars().next_back().map_or(0, char_class);
            let mut end = trimmed.len();
            if cls != 0 {
                while let Some(c) = trimmed[..end].chars().next_back() {
                    if char_class(c) != cls {
                        break;
                    }
                    end -= c.len_utf8();
                }
            }
            self.e.cmd_text.truncate(end);
            return true;
        }
        if t == UP || t == DOWN {
            let len = self.history(ty).len();
            if len == 0 {
                return true;
            }
            if t == UP {
                self.e.history_index = Some(match self.history_index {
                    None => len - 1,
                    Some(i) => i.saturating_sub(1),
                });
            } else if let Some(i) = self.history_index {
                self.e.history_index = if i + 1 >= len { None } else { Some(i + 1) };
            }
            let index = self.history_index;
            self.e.cmd_text = index
                .and_then(|i| self.history(ty).get(i).cloned())
                .unwrap_or_default();
            return true;
        }
        if (t as u32) < 0x20 || is_special(t) || t == DELETE {
            return true; // (the command line has no caret to move)
        }
        self.e.cmd_text.push(t);
        true
    }

    fn cancel_command_line(&mut self) {
        self.e.cmd_type = None;
        self.e.cmd_text.clear();
        self.e.cmd_operator = false;
        self.e.cmd_from_visual = false;
    }

    fn run_command_line(&mut self, ty: char, text: &str) {
        if ty == ':' {
            self.s.last_command = text.to_owned();
            self.run_ex_command(text);
            return;
        }
        let forward = ty == '/';
        // A trailing delimiter (/foo/) ends the pattern; offsets after it are not supported.
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        let mut pattern = pattern_of(&until_delimiter(&chars, &mut i, ty), ty);
        if pattern.is_empty() {
            pattern = self.s.last_search.clone();
        }
        if pattern.is_empty() {
            return;
        }
        self.s.last_search = pattern.clone();
        self.s.last_search_forward = forward;
        let count = self.cmd_pending.count.max(1);
        self.search_command(&pattern, forward, count);
    }

    fn search_command(&mut self, pattern: &str, forward: bool, count: usize) {
        let cur = self.b.cursor();
        let mut p = cur;
        for _ in 0..count {
            match self.search_from(p, pattern, forward, true) {
                Some(q) => p = q,
                None => return,
            }
        }
        if self.cmd_operator && !self.cmd_pending.op.is_empty() {
            // d/foo: an exclusive motion to the match.
            let m = Motion {
                to: p,
                kind: MotionKind::Exclusive,
                valid: true,
                ..Motion::default()
            };
            let range = self.range_of(&m, cur, false);
            self.record_jump(cur);
            let pending = self.cmd_pending.clone();
            self.apply_operator(&pending.op, &range, pending.reg, 1, false);
            let mut recorded = pending.clone();
            recorded.keys = "n".into(); // the repeat goes to the next match
            recorded.all = format!(
                "{}{}",
                pending.op,
                if forward == self.s.last_search_forward {
                    "n"
                } else {
                    "N"
                }
            );
            if pending.op == "c" {
                self.e.insert_command = recorded;
                self.e.insert_count = 1;
                self.e.insert_records = true;
            } else if pending.op != "y" {
                self.record_change(&recorded, false);
            }
            return;
        }
        self.record_jump(cur);
        self.move_to(p, false);
    }

    // --- Ex commands -----------------------------------------------------------------------------

    /// A line address (`None`: none given, or a mark that is not set: the message says which).
    fn parse_line_address(&mut self, text: &[char], i: &mut usize) -> Option<isize> {
        skip_blanks(text, i);
        let cur = self.b.cursor();
        let mut line: Option<isize> = None;
        if *i < text.len() {
            let c = text[*i];
            if c.is_ascii_digit() {
                line = Some(read_number(text, i) as isize - 1);
            } else if c == '.' {
                line = Some(cur.line as isize);
                *i += 1;
            } else if c == '$' {
                line = Some(self.last_line() as isize);
                *i += 1;
            } else if c == '\'' && *i + 1 < text.len() {
                let Some(p) = self.mark_position(text[*i + 1]) else {
                    self.msg_arg(Message::MarkNotSet, &text[*i + 1].to_string());
                    return None;
                };
                line = Some(p.line as isize);
                *i += 2;
            }
        }
        // Offsets: +N -N (a bare + or - is 1).
        loop {
            skip_blanks(text, i);
            if *i >= text.len() || (text[*i] != '+' && text[*i] != '-') {
                break;
            }
            let sign = if text[*i] == '+' { 1 } else { -1 };
            *i += 1;
            let mut n = 1;
            if *i < text.len() && text[*i].is_ascii_digit() {
                n = read_number(text, i) as isize;
            }
            line = Some(line.unwrap_or(cur.line as isize) + sign * n);
        }
        line
    }

    /// The range before a command: `(first, last, given)`; `None` with a message when it is
    /// invalid (or a mark is not set).
    fn parse_line_range(&mut self, text: &[char], i: &mut usize) -> Option<(usize, usize, bool)> {
        let mut given = false;
        let cur = self.b.cursor().line as isize;
        let (mut first, mut last) = (cur, cur);
        skip_blanks(text, i);
        if *i < text.len() && text[*i] == '%' {
            *i += 1;
            return Some((0, self.last_line(), true));
        }
        let before = *i;
        let a = self.parse_line_address(text, i);
        if self.message == Message::MarkNotSet {
            return None;
        }
        if let Some(a) = a {
            first = a;
            last = a;
            given = true;
        } else {
            *i = before;
        }
        skip_blanks(text, i);
        if *i < text.len() && (text[*i] == ',' || text[*i] == ';') {
            *i += 1;
            let b = match self.parse_line_address(text, i) {
                Some(b) => b,
                None => {
                    if self.message == Message::MarkNotSet {
                        return None;
                    }
                    cur
                }
            };
            if a.is_none() {
                first = cur;
            }
            last = b;
            given = true;
        }
        let last_line = self.last_line() as isize;
        if given && (first < 0 || last < 0 || first > last_line || last > last_line) {
            self.msg(Message::InvalidRange);
            return None;
        }
        if first > last {
            std::mem::swap(&mut first, &mut last);
        }
        Some((first.max(0) as usize, last.max(0) as usize, given))
    }

    pub(crate) fn run_ex_command(&mut self, input: &str) {
        let mut text = input.trim();
        while let Some(rest) = text.strip_prefix(':') {
            text = rest.trim();
        }
        if text.is_empty() {
            return;
        }
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        let Some((first, last, given)) = self.parse_line_range(&chars, &mut i) else {
            return;
        };
        skip_blanks(&chars, &mut i);
        // The command's name: letters, or one of the signs.
        let mut name_end = i;
        while name_end < chars.len() && chars[name_end].is_ascii_alphabetic() {
            name_end += 1;
        }
        let mut name: String = chars[i..name_end].iter().collect();
        if name.is_empty() && i < chars.len() && matches!(chars[i], '>' | '<' | '&') {
            name_end = i + 1;
            while name_end < chars.len() && chars[name_end] == chars[i] {
                name_end += 1;
            }
            name = chars[i..name_end].iter().collect();
        }
        let mut bang = false;
        if name_end < chars.len() && chars[name_end] == '!' {
            bang = true;
            name_end += 1;
        }
        let after_name: String = chars[name_end..].iter().collect();
        let args = after_name.trim().to_owned();
        let is = |shortest: &str, full: &str| {
            name.len() >= shortest.len() && full.starts_with(&name) && name.starts_with(shortest)
        };

        if name.is_empty() {
            if !given {
                self.msg_arg(Message::NotAnEditorCommand, text);
                return;
            }
            // :N — that line.
            let cur = self.b.cursor();
            self.record_jump(cur);
            let p = self.first_non_blank(last.min(self.last_line()));
            self.move_to(p, false);
            return;
        }
        // :s/…/…/ (also :s#…#…#: any delimiter that is no letter, digit, blank, " or |).
        if name == "s" || is("s", "substitute") {
            let rest: String = chars[i + name.chars().count()..].iter().collect();
            self.substitute(first, last, &rest);
            return;
        }
        if name == "w"
            || is("w", "write")
            || name == "wa"
            || is("wa", "wall")
            || name == "up"
            || is("up", "update")
        {
            let saved = self.b.save();
            self.msg(if saved {
                Message::Saved
            } else {
                Message::NotSaved
            });
            return;
        }
        if name == "q" || is("q", "quit") || name == "qa" || is("qa", "qall") || is("clo", "close")
        {
            self.b.quit(bang);
            return;
        }
        if name == "wq"
            || name == "x"
            || is("x", "xit")
            || is("exi", "exit")
            || name == "wqa"
            || name == "xa"
            || is("wqa", "wqall")
            || is("xa", "xall")
        {
            self.b.save();
            self.b.quit(bang);
            return;
        }
        if is("noh", "nohlsearch") {
            return;
        }
        if name == "g" || is("g", "global") || name == "v" || is("v", "vglobal") {
            let invert = bang || name.starts_with('v');
            self.global_command(first, last, given, invert, &args);
            return;
        }
        if is("norm", "normal") {
            let keys = after_name.trim_start_matches([' ', '\t']).to_owned();
            self.normal_command(first, last, given, &keys);
            return;
        }
        if name == "d" || is("d", "delete") || name == "y" || is("y", "yank") {
            let mut reg = None;
            let mut rest = args.clone();
            if let Some(r) = rest.chars().next()
                && !r.is_ascii_digit()
                && Shared::is_writable(r)
            {
                reg = Some(r);
                rest = rest[r.len_utf8()..].trim().to_owned();
            }
            let (mut first, mut last) = (first, last);
            let rest_chars: Vec<char> = rest.chars().collect();
            if rest_chars.first().is_some_and(char::is_ascii_digit) {
                // :d 3 — three lines from the last one
                let mut j = 0;
                let n = read_number(&rest_chars, &mut j);
                first = last;
                last = self.last_line().min(first + n.max(1) - 1);
            }
            let r = Range {
                from: Position::new(first, 0),
                to: Position::new(last, 0),
                linewise: true,
                valid: true,
                reversed: false,
            };
            self.apply_operator(
                if name.starts_with('d') { "d" } else { "y" },
                &r,
                reg,
                1,
                false,
            );
            return;
        }
        if name.starts_with('>') || name.starts_with('<') {
            self.begin_change();
            let levels = name.len() as i32;
            self.b.shift_lines(
                first,
                last,
                if name.starts_with('>') {
                    levels
                } else {
                    -levels
                },
            );
            self.end_change();
            let p = self.first_non_blank(first);
            self.move_to(p, false);
            return;
        }
        if name == "j" || is("j", "join") {
            self.move_to(Position::new(first, 0), false);
            self.join((last - first + 1).max(2), !bang);
            let p = self.first_non_blank(first);
            self.move_to(p, false); // (an Ex command's place, as Vim's :join)
            return;
        }
        if name == "u" || is("u", "undo") {
            self.undo(1, false);
            return;
        }
        if is("red", "redo") {
            self.undo(1, true);
            return;
        }
        if name == "&" || name == "&&" {
            // :&& keeps the last flags, :& drops them (and :&{flags} gives new ones).
            // (After a blank: no delimiter, so no pattern — & is one too.)
            self.substitute(first, last, &format!(" {}{args}", &name[1..]));
            return;
        }
        self.msg_arg(Message::NotAnEditorCommand, text);
    }

    fn substitute(&mut self, first: usize, last: usize, args: &str) {
        let command = substitute_command_of(args, self.s);
        if command.pattern.is_empty() {
            self.msg_arg(Message::PatternNotFound, "");
            return;
        }
        self.s.last_search = command.pattern.clone();
        let how = substitute_flags(&command.flags);
        let Some(compiled) =
            self.compiled_pattern(&format!("{}{}", how.case_prefix, command.pattern))
        else {
            return;
        };
        if !how.count_only {
            self.begin_change();
        }
        let done = self.substitute_lines(
            first,
            last,
            &compiled,
            &command.replacement,
            how.global,
            how.count_only,
        );
        if !how.count_only {
            self.end_change();
        }
        if done.count == 0 {
            self.msg_arg(Message::PatternNotFound, &command.pattern);
            return;
        }
        // (No change for `.`: Vim repeats no command line, `&` included.)
        if !how.count_only {
            let line = (done.last_line.unwrap_or(0) + done.added_lines).min(self.last_line());
            let p = self.first_non_blank(line);
            self.move_to(p, false);
        }
        self.e.set_message(
            Message::Substituted,
            &command.pattern,
            done.count,
            done.lines,
        );
    }

    fn substitute_lines(
        &mut self,
        first: usize,
        last: usize,
        pattern: &Pattern,
        replacement: &str,
        global: bool,
        count_only: bool,
    ) -> Substitution {
        let mut done = Substitution::default();
        for l in (first..=last).rev() {
            let s = self.line_text(l);
            let matches = substitute_matches(pattern, &s, global);
            if matches.is_empty() {
                continue;
            }
            done.count += matches.len();
            done.lines += 1;
            if done.last_line.is_none() {
                done.last_line = Some(l);
            }
            if count_only {
                continue;
            }
            // Only the changed part of the line is replaced.
            let changed = replaced_part(&s, &matches, replacement);
            done.added_lines += changed.matches('\n').count();
            let (from, to) = (matches[0].start, matches[matches.len() - 1].end);
            if !self
                .b
                .replace(Position::new(l, from), Position::new(l, to), &changed)
            {
                self.msg(Message::ReadOnly);
                break;
            }
        }
        done
    }

    fn global_command(&mut self, first: usize, last: usize, given: bool, invert: bool, args: &str) {
        if self.in_global {
            self.msg_arg(Message::NotAnEditorCommand, "global");
            return;
        }
        let Some(parsed) = pattern_command_of(args, &self.s.last_search) else {
            self.msg_arg(Message::NotAnEditorCommand, args);
            return;
        };
        if parsed.pattern.is_empty() {
            self.msg_arg(Message::PatternNotFound, "");
            return;
        }
        self.s.last_search = parsed.pattern.clone();
        let Some(compiled) = self.compiled_pattern(&parsed.pattern) else {
            return;
        };
        let (first, last) = if given {
            (first, last)
        } else {
            (0, self.last_line())
        };
        // The matching lines are marked first, then each one gets the command (a line a command
        // removed is gone from the list; the lines it moves are followed).
        let mut marked: Vec<Anchor> = Vec::new();
        let mut last_match = 0;
        for l in first..=last {
            if compiled.find(&self.line_text(l), 0).is_some() != invert {
                marked.push(self.b.line_anchor(l));
                last_match = l;
            }
        }
        if marked.is_empty() {
            self.msg_arg(Message::PatternNotFound, &parsed.pattern);
            return;
        }
        let command = parsed.rest.trim();
        if command.is_empty() {
            // :g/text/ prints the lines: the caret goes to the last one.
            let cur = self.b.cursor();
            self.record_jump(cur);
            let p = self.first_non_blank(last_match);
            self.move_to(p, false);
            return;
        }
        self.run_on_marked(&marked, command);
    }

    /// :g's `command` on each marked line still there, as one step of undo.
    fn run_on_marked(&mut self, marked: &[Anchor], command: &str) {
        let was = std::mem::replace(&mut self.e.in_global, true);
        self.b.begin_change(); // the whole of it is one step of undo
        for anchor in marked {
            let Some(line) = self.b.line_of_anchor(anchor) else {
                continue;
            };
            if line > self.last_line() {
                continue;
            }
            self.b.set_cursor(Position::new(line, 0));
            self.e.clear_message();
            self.run_ex_command(command);
            if self.message == Message::NotAnEditorCommand || self.message == Message::InvalidRange
            {
                break;
            }
        }
        self.b.end_change();
        let p = self.clamp_normal(self.b.cursor());
        self.b.set_cursor(p);
        self.e.in_global = was;
    }

    fn normal_command(&mut self, first: usize, last: usize, given: bool, keys: &str) {
        if keys.is_empty() {
            self.msg_arg(Message::NotAnEditorCommand, "normal");
            return;
        }
        let played = keys_from_notation(keys);
        let (first, last) = if given {
            (first, last)
        } else {
            let line = self.b.cursor().line;
            (line, line)
        };
        self.b.begin_change();
        // Line numbers as Vim has them: the range is counted once, whatever the keys do to the
        // text.
        let mut l = first;
        while l <= last && l <= self.last_line() {
            self.b.set_cursor(Position::new(l, 0));
            self.run_keys_now(&played);
            if self.message == Message::MacroStopped {
                break; // (too deep: no line runs it again)
            }
            l += 1;
        }
        self.b.end_change();
        if self.mode == Mode::Normal {
            let p = self.clamp_normal(self.b.cursor());
            self.b.set_cursor(p);
        }
    }
}
