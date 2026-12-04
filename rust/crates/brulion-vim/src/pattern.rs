//! Vim's search patterns for `/` `?` `:s` `:g` (docs/UI.md "Vim mode"), in Vim's "magic" syntax,
//! matched within one line:
//!
//! ```text
//!   .  [abc] [^a-z] []x] [\]x]   any character, a class (ranges, negated, a literal ] first or \])
//!   *  \+  \=  \?  \{n,m} \{n} \{n,} \{,m} \{}   repeats, greedy; \{-n,m} \{-} … the fewest
//!   \(…\)  \%(…\)  \|            a group (\1–\9, at most 9) and one that keeps nothing; alternatives
//!   ^ (first)  $ (last)  \< \>   the line's start and end (elsewhere they are the characters),
//!                                a word's start and end
//!   \s \S \d \D \w \W \a \A \l \L \u \U \x \X \h \H   classes (ASCII as in Vim, \w and \< \> the
//!                                word characters of is_word_character(): Polish words are words)
//!   \t \e \r  \. \* \[ \] \~ \/ \\ \^ \$   escaped characters (\n and \_x, which would match over a
//!                                line break, are refused)
//!   \c \C                        ignore case / match case (else smart case: a capital letter in the
//!                                pattern — not one after a backslash — matches case)
//!   \zs \ze                      where the match starts / ends (what is around them must match)
//!   \@= \@! \@<= \@<! \&          the atom before them matches (or not) ahead / behind, without
//!                                taking it (not one inside another); a\&b: b where a matches too
//!   \%[abc]                      as many of a, b, c in turn as there are
//!   \v \m \M \V                  very magic, magic, nomagic, very nomagic from there on (read by
//!                                turning the pattern into the magic syntax first)
//! ```
//!
//! The pattern is compiled into instructions run by a Pike VM: every thread advances together over
//! the line, one step per character, so the time is linear in the line's length times the
//! pattern's size — a pattern from a note never hangs the editor as a backtracking engine's
//! (`\(a*\)*b`) can. The leftmost match wins, among its threads the first by Vim's priority (greedy
//! before lazy, the first alternative first), as Vim's own engine chooses. A pattern is at most
//! 1000 characters and 4096 instructions; what Vim has beyond this list (`\@>` `\%d123` …) is
//! refused with the reason, never matched as text.
//!
//! Positions are byte offsets into the line (UTF-8).

use std::sync::Arc;

use crate::chars::{
    case_folded, is_letter_or_number, is_upper, is_word_character, simple_lower, simple_upper,
};

const SLOTS: usize = 22; // \0–\9, a start and an end each; \zs and \ze
const ZS_SLOT: usize = 20;
const ZE_SLOT: usize = 21;
type Saves = [i64; SLOTS];

/// A match in a line: `[start, end)` and the groups' spans (`None`: a group that matched nothing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub start: usize,
    pub end: usize,
    /// `[0]` the whole match, `[1]`–`[9]` the groups.
    pub groups: [Option<(usize, usize)>; 10],
}

impl Match {
    /// Group `n`'s text in `line` ("" unmatched or out of 0–9).
    pub fn text<'a>(&self, line: &'a str, n: usize) -> &'a str {
        match self.groups.get(n).copied().flatten() {
            Some((a, b)) if b >= a && b <= line.len() => line.get(a..b).unwrap_or(""),
            _ => "",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Char,
    Any,
    Class,
    Split,
    Jump,
    Save,
    LineStart,
    LineEnd,
    WordStart,
    WordEnd,
    Look,
    Match,
}

#[derive(Debug, Clone, Copy)]
struct Instruction {
    op: Op,
    ch: char,
    /// Split (x first), Jump (x), Save (x: the slot), Look (x)
    x: usize,
    /// Split (y second), Class (y: the set)
    y: usize,
}

impl Instruction {
    fn new(op: Op) -> Self {
        Self {
            op,
            ch: '\0',
            x: 0,
            y: 0,
        }
    }
    fn with(op: Op, x: usize, y: usize) -> Self {
        Self { op, ch: '\0', x, y }
    }
}

#[derive(Debug, Clone, Copy)]
struct CharRange {
    first: char,
    last: char,
}

#[derive(Debug, Clone, Default)]
struct Set {
    ranges: Vec<CharRange>,
    /// 's' 'd' 'w' 'a' 'l' 'u' 'x' 'h' (upper case: negated) inside it
    named: Vec<u8>,
    negated: bool,
}

/// A lookaround (`\@=` `\@!` `\@<=` `\@<!`, and `\&`'s branches): its own program — behind: the
/// atom's, ahead: the atom's reversed, run over the line reversed —, and whether it is negated.
#[derive(Debug, Clone)]
struct Look {
    pattern: Arc<Pattern>,
    behind: bool,
    negate: bool,
}

/// A compiled pattern (see the module's documentation).
#[derive(Debug, Clone, Default)]
pub struct Pattern {
    program: Vec<Instruction>,
    sets: Vec<Set>,
    looks: Vec<Look>,
    ignore_case: bool,
}

impl Pattern {
    pub const MAX_LENGTH: usize = 1000;
    pub const MAX_INSTRUCTIONS: usize = 4096;

    /// The pattern compiled; `Err` says why it is refused.
    pub fn compile(source: &str) -> Result<Pattern, String> {
        let pattern: Vec<char> = magic_of(&source.chars().collect::<Vec<_>>());
        if pattern.len() > Self::MAX_LENGTH {
            return Err(format!(
                "a pattern longer than {} characters",
                Self::MAX_LENGTH
            ));
        }
        Compiler::new(&pattern).compile()
    }

    /// Whether the pattern ignores case (`\c`, or smart case without a capital).
    pub fn ignores_case(&self) -> bool {
        self.ignore_case
    }

    /// The leftmost match starting at or after `from` (a byte column of `line`).
    pub fn find(&self, line: &str, from: usize) -> Option<Match> {
        self.run(line, from)
    }

    /// The last match starting before `before`, of the matches one after another from the line's
    /// start — each looked for where the last one ended, as Vim's backward search takes them
    /// ('cpoptions' c): "aa" in "aaa" before 3 is the one at 0.
    pub fn find_last(&self, line: &str, before: usize) -> Option<Match> {
        self.around_in_turn(line, before).0
    }

    /// The first match starting after `after` (`None`: before the line, -1), of the same matches
    /// one after another (Vim's forward search): on the 1 of "12", `\d\+` goes on past the 2.
    pub fn find_after(&self, line: &str, after: Option<usize>) -> Option<Match> {
        self.around_in_turn(line, after.map_or(0, |a| a + 1)).1
    }

    fn in_ranges(set: &Set, c: char) -> bool {
        set.ranges.iter().any(|r| c >= r.first && c <= r.last)
    }

    fn in_named_of(set: &Set, c: char) -> bool {
        set.named.iter().any(|&name| {
            let negated = name.is_ascii_uppercase();
            in_named(name.to_ascii_lowercase(), c) != negated
        })
    }

    fn in_set(&self, set: &Set, c: char) -> bool {
        // Ignoring case folds the characters and ranges, never \u \l (Vim's way).
        let inside = Self::in_named_of(set, c)
            || Self::in_ranges(set, c)
            || (self.ignore_case
                && (Self::in_ranges(set, simple_lower(c))
                    || Self::in_ranges(set, simple_upper(c))));
        inside != set.negated
    }

    fn same_char(&self, a: char, b: char) -> bool {
        a == b || (self.ignore_case && case_folded(a) == case_folded(b))
    }

    fn takes(&self, i: &Instruction, c: char) -> bool {
        match i.op {
            Op::Char => self.same_char(c, i.ch),
            Op::Any => true,
            _ => self.in_set(&self.sets[i.y], c),
        }
    }

    fn run(&self, line: &str, from: usize) -> Option<Match> {
        let mut m = Machine::new(self, line);
        let mut current: Vec<Thread> = Vec::new();
        let mut next: Vec<Thread> = Vec::new();
        let none: Saves = [-1; SLOTS];
        let mut matched: Option<Saves> = None;
        let mut at = crate::chars::ceil_boundary(line, from.min(line.len()));
        m.add(&mut current, 0, &none, at);
        loop {
            let c = line[at..].chars().next();
            let width = c.map_or(0, char::len_utf8);
            m.step += 1;
            next.clear();
            self.step_threads(&mut m, &current, &mut next, c, at + width, &mut matched);
            if c.is_none() {
                break;
            }
            at += width;
            // A new start at each character until a match was found (the leftmost wins): after
            // the threads already there, which an earlier start has and so come first.
            if matched.is_none() {
                m.add(&mut next, 0, &none, at);
            }
            std::mem::swap(&mut current, &mut next);
            if current.is_empty() && matched.is_some() {
                break; // (no thread left that could make it longer)
            }
        }
        matched.map(|s| match_of(&s))
    }

    /// One character's step of the VM: the threads of `current` that take `c` (none: the line's
    /// end) into `next`, the first to reach the match into `matched`.
    fn step_threads(
        &self,
        m: &mut Machine<'_>,
        current: &[Thread],
        next: &mut Vec<Thread>,
        c: Option<char>,
        after: usize,
        matched: &mut Option<Saves>,
    ) {
        for t in current {
            let i = &self.program[t.pc];
            if i.op == Op::Match {
                *matched = Some(t.saves);
                return; // (the threads after it come later in priority: dropped)
            }
            if let Some(c) = c
                && self.takes(i, c)
            {
                m.add(next, t.pc + 1, &t.saves, after);
            }
        }
    }

    /// The positions some match of this program ends at, starting anywhere (one run).
    fn match_ends(&self, line: &str) -> Vec<bool> {
        let mut ends = vec![false; line.len() + 1];
        let mut m = Machine::new(self, line);
        let mut current: Vec<Thread> = Vec::new();
        let mut next: Vec<Thread> = Vec::new();
        let none: Saves = [0; SLOTS]; // (the saves are not read here: only where matches end)
        let mut at = 0;
        m.add(&mut current, 0, &none, at);
        loop {
            let c = line[at..].chars().next();
            let width = c.map_or(0, char::len_utf8);
            m.step += 1;
            next.clear();
            for t in &current {
                let i = &self.program[t.pc];
                if i.op == Op::Match {
                    ends[at] = true;
                } else if let Some(c) = c
                    && self.takes(i, c)
                {
                    m.add(&mut next, t.pc + 1, &t.saves, at + width);
                }
            }
            if c.is_none() {
                break;
            }
            at += width;
            m.add(&mut next, 0, &none, at); // (a start at every place)
            std::mem::swap(&mut current, &mut next);
        }
        ends
    }

    /// Where look `index` holds in `line` (a flag for each byte position, the line's end included;
    /// a negated one where its atom does not match): in one run over the line, so a lookaround
    /// costs the line's length times its size.
    fn look_bits(&self, index: usize, line: &str) -> Vec<bool> {
        let l = &self.looks[index];
        // Behind: where a match of the atom ends; ahead: where one starts — where the reversed
        // atom's match ends in the reversed line.
        let ends = if l.behind {
            l.pattern.match_ends(line)
        } else {
            let reversed: String = line.chars().rev().collect();
            l.pattern.match_ends(&reversed)
        };
        let n = ends.len();
        (0..n)
            .map(|p| ends[if l.behind { p } else { n - 1 - p }] != l.negate)
            .collect()
    }

    /// The match after `m` of the matches one after another: looked for where `m` ended (an empty
    /// one: a character on); none at the line's end.
    fn next_in_turn(&self, line: &str, m: &Match) -> Option<Match> {
        let mut next = m.end;
        if next == m.start {
            if next >= line.len() {
                return None;
            }
            next = crate::chars::next_char_start(line, next);
        }
        self.find(line, next)
    }

    /// The matches one after another from the line's start, split at `column`: the last one
    /// starting before it, the first one starting at or after it.
    fn around_in_turn(&self, line: &str, column: usize) -> (Option<Match>, Option<Match>) {
        // The matches one after another, as Vim's searches take them with 'cpoptions' c.
        let mut before = None;
        let mut m = self.find(line, 0);
        while let Some(found) = m {
            if found.start >= column {
                break;
            }
            before = Some(found);
            m = self.next_in_turn(line, &found);
        }
        (before, m)
    }
}

fn match_of(saves: &Saves) -> Match {
    let span = |a: i64, b: i64| (a >= 0 && b >= a).then_some((a as usize, b as usize));
    let mut groups = [None; 10];
    for (g, slot) in groups.iter_mut().enumerate() {
        *slot = span(saves[2 * g], saves[2 * g + 1]);
    }
    // \zs and \ze move the match's ends (\0, &), not the groups'.
    let start = if saves[ZS_SLOT] >= 0 {
        saves[ZS_SLOT]
    } else {
        saves[0]
    };
    let end = if saves[ZE_SLOT] >= 0 {
        saves[ZE_SLOT].max(start)
    } else {
        saves[1]
    };
    groups[0] = span(start, end);
    Match {
        start: start.max(0) as usize,
        end: end.max(start).max(0) as usize,
        groups,
    }
}

/// Vim's ASCII classes as ranges (\s and \w apart).
const NAMED_RANGES: &[(u8, char, char)] = &[
    (b'd', '0', '9'),
    (b'a', 'a', 'z'),
    (b'a', 'A', 'Z'),
    (b'l', 'a', 'z'),
    (b'u', 'A', 'Z'),
    (b'x', '0', '9'),
    (b'x', 'a', 'f'),
    (b'x', 'A', 'F'),
    (b'h', '_', '_'),
    (b'h', 'a', 'z'),
    (b'h', 'A', 'Z'),
];

/// A named class's character (Vim's \s \d \w \a \l \u \x \h; \w also any language's letters).
fn in_named(name: u8, c: char) -> bool {
    match name {
        b'w' => is_word_character(c),
        b's' => c == ' ' || c == '\t',
        _ => NAMED_RANGES
            .iter()
            .any(|&(n, first, last)| n == name && c >= first && c <= last),
    }
}

/// Whether `e` after a backslash names a class (\s \S \d \D …).
fn is_class_escape(e: char) -> bool {
    "sSdDwWaAlLuUxXhH".contains(e)
}

// --- the Pike VM -------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Thread {
    pc: usize,
    saves: Saves,
}

fn consumes(op: Op) -> bool {
    matches!(op, Op::Char | Op::Any | Op::Class)
}

struct Machine<'a> {
    owner: &'a Pattern,
    line: &'a str,
    /// The step an instruction was last added in.
    seen: Vec<i64>,
    step: i64,
    /// (add()'s, kept: no allocation per thread)
    stack: Vec<Thread>,
    /// Where each lookaround holds, once asked.
    looks: Vec<Option<Vec<bool>>>,
}

impl<'a> Machine<'a> {
    fn new(owner: &'a Pattern, line: &'a str) -> Self {
        Self {
            owner,
            line,
            seen: vec![-1; owner.program.len()],
            step: 0,
            stack: Vec::new(),
            looks: vec![None; owner.looks.len()],
        }
    }

    /// Adds the thread at `pc0` and whatever it reaches without a character, in priority order.
    fn add(&mut self, list: &mut Vec<Thread>, pc0: usize, saves0: &Saves, at: usize) {
        // (Most threads stand on a character: straight onto the list, past the stack.)
        if consumes(self.owner.program[pc0].op) {
            if self.seen[pc0] != self.step {
                self.seen[pc0] = self.step;
                list.push(Thread {
                    pc: pc0,
                    saves: *saves0,
                });
            }
            return;
        }
        self.stack.clear();
        self.stack.push(Thread {
            pc: pc0,
            saves: *saves0,
        });
        while let Some(mut t) = self.stack.pop() {
            if self.seen[t.pc] == self.step {
                continue;
            }
            self.seen[t.pc] = self.step;
            if !self.expand(&mut t, at) {
                list.push(t);
            }
        }
    }

    /// Follows `t` where it goes without a character (onto the stack); false: it stands on a
    /// character or the match.
    fn expand(&mut self, t: &mut Thread, at: usize) -> bool {
        let i = self.owner.program[t.pc];
        match i.op {
            Op::Jump => {
                self.stack.push(Thread {
                    pc: i.x,
                    saves: t.saves,
                });
                true
            }
            Op::Split => {
                self.stack.push(Thread {
                    pc: i.y,
                    saves: t.saves,
                }); // (the second goes on first: taken after)
                self.stack.push(Thread {
                    pc: i.x,
                    saves: t.saves,
                });
                true
            }
            Op::Save => {
                t.saves[i.x] = at as i64;
                self.stack.push(Thread {
                    pc: t.pc + 1,
                    saves: t.saves,
                });
                true
            }
            Op::Char | Op::Any | Op::Class | Op::Match => false,
            _ => {
                if self.passes(&i, at) {
                    self.stack.push(Thread {
                        pc: t.pc + 1,
                        saves: t.saves,
                    });
                }
                true
            }
        }
    }

    /// Whether the assertion `i` (^ $ \< \> a lookaround) holds at `at`.
    fn passes(&mut self, i: &Instruction, at: usize) -> bool {
        match i.op {
            Op::LineStart => at == 0,
            Op::LineEnd => at == self.line.len(),
            Op::Look => self.look_holds(i.x, at),
            _ => self.at_word_edge(at, i.op == Op::WordStart),
        }
    }

    fn look_holds(&mut self, index: usize, at: usize) -> bool {
        if self.looks[index].is_none() {
            self.looks[index] = Some(self.owner.look_bits(index, self.line));
        }
        self.looks[index]
            .as_ref()
            .and_then(|bits| bits.get(at).copied())
            .unwrap_or(false)
    }

    fn at_word_edge(&self, at: usize, start: bool) -> bool {
        let after = self.line[at..]
            .chars()
            .next()
            .is_some_and(is_word_character);
        let before = self.line[..at]
            .chars()
            .next_back()
            .is_some_and(is_word_character);
        if start {
            after && !before
        } else {
            before && !after
        }
    }
}

// --- the syntax tree ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Char,
    Any,
    Class,
    LineStart,
    LineEnd,
    WordStart,
    WordEnd,
    Group,
    Concat,
    Alt,
    Repeat,
    MatchStart,
    MatchEnd,
    /// min: 1 behind, max: 1 negated
    Look,
}

#[derive(Debug, Clone)]
struct Node {
    kind: Kind,
    ch: char,
    /// Class: the set; Group: the group's number (None keeps nothing)
    index: Option<usize>,
    /// Repeat (max None: no end); Look: min 1 behind, max Some(1) negated
    min: usize,
    max: Option<usize>,
    /// Repeat
    greedy: bool,
    children: Vec<Node>,
}

fn leaf(kind: Kind) -> Node {
    Node {
        kind,
        ch: '\0',
        index: None,
        min: 0,
        max: None,
        greedy: true,
        children: Vec::new(),
    }
}

fn leaf_char(c: char) -> Node {
    Node {
        ch: c,
        ..leaf(Kind::Char)
    }
}

fn leaf_class(index: usize) -> Node {
    Node {
        index: Some(index),
        ..leaf(Kind::Class)
    }
}

/// `n` matching the same text backwards: its sequences turned round, ^ and $, \< and \> swapped
/// (a lookahead's atom, run over the line reversed); \zs \ze mean nothing there.
fn reversed(n: &Node) -> Node {
    let kind = match n.kind {
        Kind::LineStart => Kind::LineEnd,
        Kind::LineEnd => Kind::LineStart,
        Kind::WordStart => Kind::WordEnd,
        Kind::WordEnd => Kind::WordStart,
        Kind::MatchStart | Kind::MatchEnd => Kind::Concat,
        k => k,
    };
    let mut children: Vec<Node> = n.children.iter().map(reversed).collect();
    if n.kind == Kind::Concat {
        children.reverse();
    }
    Node {
        kind,
        children,
        ..n.clone()
    }
}

fn is_assertion(k: Kind) -> bool {
    matches!(
        k,
        Kind::LineStart
            | Kind::LineEnd
            | Kind::WordStart
            | Kind::WordEnd
            | Kind::MatchStart
            | Kind::MatchEnd
            | Kind::Look
    )
}

/// A repeat's bounds (None: none above) and whether it takes the most.
#[derive(Debug, Clone, Copy)]
struct Repeat {
    min: usize,
    max: Option<usize>,
    greedy: bool,
}

/// A bound of \{n,m}: "" `empty`, else a number of 0–1000; `Err` otherwise.
fn bound_of(text: &str, empty: Option<usize>) -> Result<Option<usize>, ()> {
    if text.is_empty() {
        return Ok(empty);
    }
    // (QString::toInt: an optional sign, digits, blanks around)
    let t = text.trim();
    let n: i64 = t.parse().map_err(|_| ())?;
    if (0..=1000).contains(&n) {
        Ok(Some(n as usize))
    } else {
        Err(())
    }
}

/// \{…}'s inside ("2,3", "-1,", "", "4") as bounds; `None` when it is no count.
fn bounds_of(inside: &str) -> Option<Repeat> {
    let mut inside = inside;
    if let Some(s) = inside.strip_suffix('\\') {
        inside = s; // (\{n,m\} is Vim's too)
    }
    let greedy = !inside.starts_with('-');
    if !greedy {
        inside = &inside[1..];
    }
    let (low, high) = match inside.find(',') {
        None => (bound_of(inside, Some(0)), bound_of(inside, None)),
        Some(comma) => (
            bound_of(&inside[..comma], Some(0)),
            bound_of(&inside[comma + 1..], None),
        ),
    };
    let (Ok(low), Ok(high)) = (low, high) else {
        return None;
    };
    let low = low.unwrap_or(0);
    if let Some(h) = high
        && h < low
    {
        return None;
    }
    Some(Repeat {
        min: low,
        max: high,
        greedy,
    })
}

// --- parsing and compiling ----------------------------------------------------------------------

struct Compiler<'a> {
    text: &'a [char],
    at: usize,
    groups: usize,
    /// -1 \c, 1 \C, 0 smart case
    case: i8,
    in_look: bool,
    capital: bool,
    error: Option<String>,
    pattern: Pattern,
}

impl<'a> Compiler<'a> {
    fn new(text: &'a [char]) -> Self {
        Self {
            text,
            at: 0,
            groups: 0,
            case: 0,
            in_look: false,
            capital: false,
            error: None,
            pattern: Pattern::default(),
        }
    }

    fn compile(mut self) -> Result<Pattern, String> {
        let tree = self.alternation();
        if self.error.is_none() && self.at < self.text.len() {
            self.fail("\\) without \\(".into());
        }
        if self.error.is_none()
            && let Some(tree) = tree
        {
            self.emit_program(&tree);
        }
        if let Some(e) = self.error {
            return Err(e);
        }
        let mut pattern = self.pattern;
        pattern.ignore_case = if self.case == 0 {
            !self.capital
        } else {
            self.case < 0
        };
        let sets = pattern.sets.clone();
        let ignore = pattern.ignore_case;
        for l in &mut pattern.looks {
            let mut sub = (*l.pattern).clone();
            sub.sets = sets.clone();
            sub.ignore_case = ignore;
            l.pattern = Arc::new(sub);
        }
        Ok(pattern)
    }

    fn ok(&self) -> bool {
        self.error.is_none()
    }

    fn fail(&mut self, why: String) {
        if self.error.is_none() {
            self.error = Some(why);
        }
    }

    fn at_end(&self) -> bool {
        self.at >= self.text.len()
    }

    fn cur(&self) -> char {
        self.text[self.at]
    }

    fn peek_escape(&self, c: char) -> bool {
        self.at + 1 < self.text.len() && self.text[self.at] == '\\' && self.text[self.at + 1] == c
    }

    fn at_branch_end(&self) -> bool {
        self.at_end() || self.peek_escape('|') || self.peek_escape(')') || self.peek_escape('&')
    }

    fn alternation(&mut self) -> Option<Node> {
        let mut alt = leaf(Kind::Alt);
        alt.children.push(self.branch()?);
        while self.ok() && self.peek_escape('|') {
            self.at += 2;
            let b = self.branch()?;
            alt.children.push(b);
        }
        if alt.children.len() == 1 {
            alt.children.pop()
        } else {
            Some(alt)
        }
    }

    /// concat \& concat …: the last one where all the others match too (lookaheads before it).
    fn branch(&mut self) -> Option<Node> {
        let mut last = self.concat();
        if !self.peek_escape('&') {
            return Some(last);
        }
        let mut seq = leaf(Kind::Concat);
        while self.ok() && self.peek_escape('&') {
            self.at += 2;
            seq.children.push(look(last, false, false));
            last = self.concat();
        }
        seq.children.push(last);
        Some(seq)
    }

    fn concat(&mut self) -> Node {
        let mut seq = leaf(Kind::Concat);
        let start = self.at;
        while self.ok() && !self.at_branch_end() {
            let first = self.at == start;
            if let Some(p) = self.piece(first) {
                seq.children.push(p);
            }
        }
        seq
    }

    /// An atom and its repeat; None for \c \C (they only set the case).
    fn piece(&mut self, first: bool) -> Option<Node> {
        let atom = self.atom(first);
        let mut atom = match atom {
            Some(a) if self.ok() => a,
            other => return other,
        };
        if self.peek_escape('@') {
            return self.look_operator(atom);
        }
        if let Some(r) = self.repeat_operator() {
            if is_assertion(atom.kind) {
                self.fail("nothing to repeat".into());
                return None;
            }
            let mut repeat = leaf(Kind::Repeat);
            repeat.min = r.min;
            repeat.max = r.max;
            repeat.greedy = r.greedy;
            repeat.children.push(atom);
            atom = repeat;
            if self.ok() && self.repeat_next() {
                self.fail("a repeat of a repeat".into());
            }
        }
        Some(atom)
    }

    /// \@= \@! \@<= \@<! after `atom` (\@> and a limit's digits refused).
    fn look_operator(&mut self, atom: Node) -> Option<Node> {
        self.at += 2;
        let rest = &self.text[self.at..];
        let kinds: [&[char]; 4] = [&['='], &['!'], &['<', '='], &['<', '!']];
        for (k, kind) in kinds.iter().enumerate() {
            if rest.starts_with(kind) {
                self.at += kind.len();
                return Some(look(atom, k >= 2, k % 2 == 1));
            }
        }
        let first: String = rest.iter().take(1).collect();
        self.fail(format!("not supported: \\@{first}"));
        None
    }

    fn repeat_next(&self) -> bool {
        (!self.at_end() && self.cur() == '*')
            || self.peek_escape('+')
            || self.peek_escape('=')
            || self.peek_escape('?')
            || self.peek_escape('{')
    }

    /// The repeat at the reading place, read; None: none (or a malformed count: the error).
    fn repeat_operator(&mut self) -> Option<Repeat> {
        if !self.at_end() && self.cur() == '*' {
            self.at += 1;
            return Some(Repeat {
                min: 0,
                max: None,
                greedy: true,
            });
        }
        if self.peek_escape('+') {
            self.at += 2;
            return Some(Repeat {
                min: 1,
                max: None,
                greedy: true,
            });
        }
        if self.peek_escape('=') || self.peek_escape('?') {
            self.at += 2;
            return Some(Repeat {
                min: 0,
                max: Some(1),
                greedy: true,
            });
        }
        if !self.peek_escape('{') {
            return None;
        }
        self.at += 2;
        let Some(close) = self.text[self.at..].iter().position(|&c| c == '}') else {
            self.fail("\\{ without }".into());
            return None;
        };
        let close = self.at + close;
        let inside: String = self.text[self.at..close].iter().collect();
        self.at = close + 1;
        let r = bounds_of(&inside);
        if r.is_none() {
            self.fail(format!("\\{{{inside}}} is no count"));
        }
        r
    }

    fn atom(&mut self, first: bool) -> Option<Node> {
        let c = self.cur();
        if c == '\\' {
            return self.escaped();
        }
        if c == '[' {
            return self.set();
        }
        self.at += 1;
        if c == '.' {
            return Some(leaf(Kind::Any));
        }
        if c == '^' && first {
            return Some(leaf(Kind::LineStart));
        }
        if c == '$' && self.at_branch_end() {
            return Some(leaf(Kind::LineEnd));
        }
        self.capital = self.capital || is_upper(c);
        Some(leaf_char(c))
    }

    fn escaped(&mut self) -> Option<Node> {
        if self.at + 1 >= self.text.len() {
            self.fail("a pattern ends in \\".into());
            self.at = self.text.len();
            return None;
        }
        let e = self.text[self.at + 1];
        self.at += 2;
        let structural = self.escaped_structure(e);
        if structural.is_some() || !self.ok() || e == 'c' || e == 'C' {
            return structural;
        }
        self.escaped_character(e)
    }

    /// \( \%( \< \> \c \C and the repeats where nothing is to repeat; None for the rest.
    fn escaped_structure(&mut self, e: char) -> Option<Node> {
        if e == 'c' || e == 'C' {
            self.case = if e == 'c' { -1 } else { 1 };
            return None;
        }
        if "+=?{".contains(e) {
            self.fail("nothing to repeat".into());
            return None;
        }
        if e == '@' || e == '&' {
            self.fail("nothing to repeat".into()); // (a lookaround or \& with nothing before it)
            return None;
        }
        match e {
            '(' => self.group(true),
            '%' => self.non_capturing(),
            '<' => Some(leaf(Kind::WordStart)),
            '>' => Some(leaf(Kind::WordEnd)),
            'z' => self.match_edge(),
            _ => None,
        }
    }

    /// \%[abc]: a, then b, then c as far as they are there — \%(a\%(b\%(c\)\=\)\=\)\=.
    fn optional_sequence(&mut self) -> Option<Node> {
        let items = self.sequence_items();
        if !self.ok() {
            return None;
        }
        let mut tail: Option<Node> = None;
        for item in items.into_iter().rev() {
            tail = Some(optional_then(item, tail));
        }
        tail
    }

    /// \%[…]'s atoms up to its ], read (and the ]).
    fn sequence_items(&mut self) -> Vec<Node> {
        let mut items = Vec::new();
        while self.ok() && !self.at_end() && self.cur() != ']' {
            if let Some(a) = self.atom(false) {
                items.push(a);
            }
        }
        if self.ok() && self.at_end() {
            self.fail("\\%[ without ]".into());
        }
        if self.ok() && items.is_empty() {
            self.fail("\\%[] is empty".into());
        }
        self.at += 1;
        items
    }

    /// \zs \ze: where the match starts and ends (the rest of the pattern must match all the same).
    fn match_edge(&mut self) -> Option<Node> {
        let c = if self.at_end() {
            None
        } else {
            Some(self.cur())
        };
        if c == Some('s') || c == Some('e') {
            self.at += 1;
            return Some(leaf(if c == Some('s') {
                Kind::MatchStart
            } else {
                Kind::MatchEnd
            }));
        }
        self.fail(format!(
            "not supported: \\z{}",
            c.map(String::from).unwrap_or_default()
        ));
        None
    }

    fn non_capturing(&mut self) -> Option<Node> {
        if !self.at_end() && self.cur() == '(' {
            self.at += 1;
            return self.group(false);
        }
        if !self.at_end() && self.cur() == '[' {
            self.at += 1;
            return self.optional_sequence();
        }
        let next = if self.at_end() {
            String::new()
        } else {
            self.cur().to_string()
        };
        self.fail(format!("not supported: \\%{next}"));
        None
    }

    /// \t \e \r \n, a class (\s \d …), or the character itself (\. \* \[ \/ \\ …).
    fn escaped_character(&mut self, e: char) -> Option<Node> {
        // (\n and \_ would match over a line break: a pattern matches within one line)
        if e == 'n' || e == '_' {
            self.fail(format!(
                "not supported: \\{e} (a pattern matches within one line)"
            ));
            return None;
        }
        match e {
            't' => return Some(leaf_char('\t')),
            'e' => return Some(leaf_char('\u{1b}')),
            'r' => return Some(leaf_char('\r')),
            _ => {}
        }
        if is_class_escape(e) {
            let set = Set {
                named: vec![e as u8],
                ..Set::default()
            };
            self.pattern.sets.push(set);
            return Some(leaf_class(self.pattern.sets.len() - 1));
        }
        if is_letter_or_number(e) {
            self.fail(format!("not supported: \\{e}"));
            return None;
        }
        Some(leaf_char(e))
    }

    fn group(&mut self, capture: bool) -> Option<Node> {
        let number = if capture {
            self.groups += 1;
            Some(self.groups)
        } else {
            None
        };
        if number.is_some_and(|n| n > 9) {
            self.fail("more than 9 groups".into());
            return None;
        }
        let inner = self.alternation();
        if self.ok() && !self.peek_escape(')') {
            self.fail("\\( without \\)".into());
        }
        if !self.ok() {
            return None;
        }
        self.at += 2;
        let mut g = leaf(Kind::Group);
        g.index = number;
        g.children.push(inner?);
        Some(g)
    }

    fn set(&mut self) -> Option<Node> {
        let mut s = Set::default();
        self.at += 1;
        if !self.at_end() && self.cur() == '^' {
            s.negated = true;
            self.at += 1;
        }
        let mut first = true;
        while self.ok() {
            if self.at_end() {
                self.fail("[ without ]".into());
                return None;
            }
            if self.cur() == ']' && !first {
                break;
            }
            self.set_item(&mut s);
            first = false;
        }
        if !self.ok() {
            return None;
        }
        self.at += 1; // ]
        self.pattern.sets.push(s);
        Some(leaf_class(self.pattern.sets.len() - 1))
    }

    /// One item of a [ ]: a character, a range a-z, or a class \s \d … — into `s`.
    fn set_item(&mut self, s: &mut Set) {
        let Some(from) = self.set_char(s) else {
            return;
        };
        let mut to = from;
        if self.at + 1 < self.text.len() && self.cur() == '-' && self.text[self.at + 1] != ']' {
            self.at += 1;
            match self.set_char(s) {
                Some(t) if t >= from => to = t,
                _ => {
                    self.fail("a range that goes back in [ ]".into());
                    return;
                }
            }
        }
        self.capital = self.capital || is_upper(from);
        s.ranges.push(CharRange {
            first: from,
            last: to,
        });
    }

    /// One character of a [ ] (an escape: \] \\ \- \^ \t), or a class \s \d … into `s`; None: it
    /// was a class.
    fn set_char(&mut self, s: &mut Set) -> Option<char> {
        if self.cur() == '\\' && self.at + 1 < self.text.len() {
            let e = self.text[self.at + 1];
            self.at += 2;
            if is_class_escape(e) {
                s.named.push(e as u8);
                return None;
            }
            return Some(if e == 't' { '\t' } else { e });
        }
        let c = self.cur();
        self.at += 1;
        Some(c)
    }

    // --- emitting ---

    fn add(&mut self, i: Instruction) -> usize {
        self.pattern.program.push(i);
        self.pattern.program.len() - 1
    }

    fn here(&self) -> usize {
        self.pattern.program.len()
    }

    fn too_large(&self) -> bool {
        self.pattern.program.len() > Pattern::MAX_INSTRUCTIONS
    }

    fn emit_program(&mut self, tree: &Node) {
        self.add(Instruction::with(Op::Save, 0, 0)); // (the match's start and end: \0)
        self.emit(tree);
        self.add(Instruction::with(Op::Save, 1, 0));
        self.add(Instruction::new(Op::Match));
        if self.too_large() {
            self.fail("the pattern is too large".into());
        }
    }

    fn emit(&mut self, n: &Node) {
        if self.too_large() {
            return;
        }
        let leaf_op = match n.kind {
            Kind::Char => Some(Op::Char),
            Kind::Any => Some(Op::Any),
            Kind::Class => Some(Op::Class),
            Kind::LineStart => Some(Op::LineStart),
            Kind::LineEnd => Some(Op::LineEnd),
            Kind::WordStart => Some(Op::WordStart),
            Kind::WordEnd => Some(Op::WordEnd),
            _ => None,
        };
        if let Some(op) = leaf_op {
            self.add(Instruction {
                op,
                ch: n.ch,
                x: 0,
                y: n.index.unwrap_or(0),
            });
            return;
        }
        match n.kind {
            Kind::Group => self.emit_group(n),
            Kind::Concat => {
                for c in &n.children {
                    self.emit(c);
                }
            }
            Kind::Alt => self.emit_alt(n),
            Kind::MatchStart => {
                self.add(Instruction::with(Op::Save, ZS_SLOT, 0));
            }
            Kind::MatchEnd => {
                self.add(Instruction::with(Op::Save, ZE_SLOT, 0));
            }
            Kind::Look => self.emit_look(n),
            _ => self.emit_repeat(n),
        }
    }

    /// A lookaround's own program (the sets are the pattern's), then a Look of it here.
    fn emit_look(&mut self, n: &Node) {
        if self.in_look {
            self.fail("not supported: a look inside a look".into());
            return;
        }
        let behind = n.min == 1;
        let outer = std::mem::take(&mut self.pattern.program);
        self.in_look = true;
        let atom = if behind {
            n.children[0].clone()
        } else {
            reversed(&n.children[0])
        };
        self.emit(&atom);
        self.add(Instruction::new(Op::Match));
        self.in_look = false;
        let sub = Pattern {
            program: std::mem::replace(&mut self.pattern.program, outer),
            ..Pattern::default()
        };
        self.pattern.looks.push(Look {
            pattern: Arc::new(sub),
            behind,
            negate: n.max == Some(1),
        });
        let index = self.pattern.looks.len() - 1;
        self.add(Instruction::with(Op::Look, index, 0));
    }

    fn emit_group(&mut self, n: &Node) {
        if let Some(index) = n.index {
            self.add(Instruction::with(Op::Save, 2 * index, 0));
        }
        self.emit(&n.children[0]);
        if let Some(index) = n.index {
            self.add(Instruction::with(Op::Save, 2 * index + 1, 0));
        }
    }

    fn emit_alt(&mut self, n: &Node) {
        let mut jumps = Vec::new();
        let count = n.children.len();
        for child in &n.children[..count - 1] {
            if self.too_large() {
                break;
            }
            let split = self.add(Instruction::new(Op::Split));
            self.pattern.program[split].x = self.here();
            self.emit(child);
            jumps.push(self.add(Instruction::new(Op::Jump)));
            let here = self.here();
            self.pattern.program[split].y = here;
        }
        self.emit(&n.children[count - 1]);
        let here = self.here();
        for j in jumps {
            self.pattern.program[j].x = here;
        }
    }

    /// A split whose first branch is the next instruction and second `later` (greedy), or the
    /// other way round.
    fn set_split(&mut self, split: usize, later: usize, greedy: bool) {
        let i = &mut self.pattern.program[split];
        i.x = if greedy { split + 1 } else { later };
        i.y = if greedy { later } else { split + 1 };
    }

    fn emit_repeat(&mut self, n: &Node) {
        let body = &n.children[0];
        for _ in 0..n.min {
            if self.too_large() {
                break;
            }
            self.emit(body);
        }
        let Some(max) = n.max else {
            let lp = self.add(Instruction::new(Op::Split));
            self.emit(body);
            self.add(Instruction::with(Op::Jump, lp, 0));
            let here = self.here();
            self.set_split(lp, here, n.greedy);
            return;
        };
        let mut splits = Vec::new();
        for _ in n.min..max {
            if self.too_large() {
                break;
            }
            splits.push(self.add(Instruction::new(Op::Split)));
            self.emit(body);
        }
        let here = self.here();
        for s in splits {
            self.set_split(s, here, n.greedy);
        }
    }
}

fn look(atom: Node, behind: bool, negate: bool) -> Node {
    let mut n = leaf(Kind::Look);
    n.min = usize::from(behind);
    n.max = Some(usize::from(negate));
    n.children.push(atom);
    n
}

/// \%(item then\)\=
fn optional_then(item: Node, then: Option<Node>) -> Node {
    let mut seq = leaf(Kind::Concat);
    seq.children.push(item);
    if let Some(t) = then {
        seq.children.push(t);
    }
    let mut optional = leaf(Kind::Repeat);
    optional.min = 0;
    optional.max = Some(1);
    optional.greedy = true;
    optional.children.push(seq);
    optional
}

// --- \v \m \M \V ----------------------------------------------------------------------------------

/// Vim's \v \m \M \V: how much of the pattern is special without a backslash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Very,
    Magic,
    No,
    VeryNo,
}

/// Characters special without a backslash in very magic mode beyond magic's (with it, literal).
fn very_magic_special(c: char) -> bool {
    "()|+=?{@%<>".contains(c)
}

/// Characters special without a backslash in magic mode that nomagic (\M) and very nomagic (\V)
/// make literal (and special with one).
fn magic_special(c: char, mode: Level) -> bool {
    ".*[~".contains(c) || (mode == Level::VeryNo && (c == '^' || c == '$'))
}

/// The class from `i` (just after its `[`) up to its `]`, copied as it is.
fn copy_class(s: &[char], mut i: usize, out: &mut Vec<char>) -> usize {
    let start = i;
    if i < s.len() && s[i] == '^' {
        out.push(s[i]);
        i += 1;
    }
    while i < s.len() {
        out.push(s[i]);
        if s[i] == '\\' && i + 1 < s.len() {
            i += 1;
            out.push(s[i]);
        } else if s[i] == ']' && i > start + usize::from(s.get(start) == Some(&'^')) {
            return i + 1;
        }
        i += 1;
    }
    i
}

/// One character `c` of `mode` (escaped: after a backslash) as the magic syntax writes it.
fn magic_character(c: char, escaped: bool, mode: Level, out: &mut Vec<char>) {
    let special = if mode == Level::Very {
        very_magic_special(c)
    } else {
        mode != Level::Magic && magic_special(c, mode)
    };
    if !special {
        if escaped {
            out.push('\\');
        }
        out.push(c);
        return;
    }
    // In very magic the plain one is special, the escaped one literal; in (very) nomagic the other way.
    let want_special = (mode == Level::Very) != escaped;
    if want_special == (mode == Level::Very) {
        out.push('\\');
    }
    out.push(c);
}

/// \v \m \M \V: the mode `e` after a backslash switches to; None: none of them.
fn mode_switch(e: char) -> Option<Level> {
    match e {
        'v' => Some(Level::Very),
        'm' => Some(Level::Magic),
        'M' => Some(Level::No),
        'V' => Some(Level::VeryNo),
        _ => None,
    }
}

fn ends_with(out: &[char], s: &str) -> bool {
    let tail: Vec<char> = s.chars().collect();
    out.ends_with(&tail)
}

/// `c` appended as magic writes it; true when it starts a [ ] class.
fn append_magic(out: &mut Vec<char>, c: char, escaped: bool, mode: Level) -> bool {
    // (very magic's %( is magic's \%(, its @= @<! … magic's \@= \@<!: what follows plain)
    let plain = mode == Level::Very
        && !escaped
        && ((c == '(' && ends_with(out, "\\%")) || ends_with(out, "\\@") || ends_with(out, "\\@<"));
    let before = out.len();
    if plain {
        out.push(c);
    } else {
        magic_character(c, escaped, mode, out);
    }
    out.len() == before + 1 && out[before] == '['
}

/// `pattern` in the magic syntax the compiler reads: \v \m \M \V switch how much is special from
/// there on (Vim's), [ ] classes stay as they are.
fn magic_of(pattern: &[char]) -> Vec<char> {
    let mut out = Vec::with_capacity(pattern.len());
    let mut mode = Level::Magic;
    let mut i = 0;
    while i < pattern.len() {
        let escaped = pattern[i] == '\\' && i + 1 < pattern.len();
        if escaped {
            i += 1;
        }
        let c = pattern[i];
        if escaped && let Some(m) = mode_switch(c) {
            mode = m;
            i += 1;
            continue;
        }
        if append_magic(&mut out, c, escaped, mode) {
            i = copy_class(pattern, i + 1, &mut out);
            continue;
        }
        i += 1;
    }
    out
}
