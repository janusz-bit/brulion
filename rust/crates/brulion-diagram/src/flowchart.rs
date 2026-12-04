//! Flowcharts (`graph` / `flowchart`): the model, the parser (Mermaid's statements), the layout
//! (node shapes sized around their text, subgraphs laid out from the inside out — each one a
//! layered graph of its own, then a box in the graph around it, in its own `direction` — links
//! between the levels drawn from shape to shape through their bends) and the scene.
//!
//! The parser walks the statement as characters; the C++ walks UTF-16 units, but every decision
//! is about an ASCII character or `QChar`'s tests, which see a character above U+FFFF as two
//! surrogates that are neither (the same as one character that is neither).

use crate::common::{
    Head, Statement, Style, TextBlock, add_head, append_arc, cap_length, clean_label, ellipse_path,
    excerpt, head_inset, is_id_char, layout_text, make_error, parse_style, path_item, polygon_path,
    rect_path, rounded_rect_path, statements, text_item, text_on, unit_vector,
};
use crate::layered::{LayerEdge, LayerNode, LayerOptions, layered};
use crate::{
    Align, Dash, Error, ErrorCode, Item, Metrics, Paint, PathOp, PathOpKind, PointF, RectF, Role,
    Scene, SizeF, limits, qt,
};
use regex::Regex;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Direction {
    #[default]
    TB,
    BT,
    LR,
    RL,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum NodeShape {
    /// A[text]
    #[default]
    Rect,
    /// A(text)
    Rounded,
    /// A([text])
    Stadium,
    /// A[[text]]
    Subroutine,
    /// A[(text)]
    Cylinder,
    /// A((text))
    Circle,
    /// A(((text)))
    DoubleCircle,
    /// A>text]
    Asymmetric,
    /// A{text}
    Rhombus,
    /// A{{text}}
    Hexagon,
    /// A[/text/]
    Parallelogram,
    /// A[\text\]
    ParallelogramAlt,
    /// A[/text\]
    Trapezoid,
    /// A[\text/]
    TrapezoidAlt,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct FlowNode {
    pub id: String,
    /// '\n' between lines.
    pub label: String,
    pub shape: NodeShape,
    /// A shape or label was given (not just named in a link).
    pub defined: bool,
    pub classes: Vec<String>,
    /// The final style (classDef default, classes, `style`).
    pub style: Style,
    pub cluster: i32,
    pub line: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum LinkStroke {
    #[default]
    Solid,
    Dotted,
    Thick,
    Invisible,
}

/// An end of a link: a node or a subgraph (`A --> sub1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) struct FlowEnd {
    pub index: i32,
    pub cluster: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FlowEdge {
    pub from: FlowEnd,
    pub to: FlowEnd,
    pub label: String,
    pub stroke: LinkStroke,
    pub start_head: Head,
    pub end_head: Head,
    /// `-->` 1, `--->` 2 …: the ranks the link spans at least.
    pub length: i32,
    pub style: Style,
    pub line: i32,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct FlowCluster {
    pub id: String,
    pub title: String,
    pub parent: i32,
    pub direction: Option<Direction>,
    pub classes: Vec<String>,
    pub style: Style,
    pub line: i32,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Flowchart {
    pub direction: Direction,
    pub nodes: Vec<FlowNode>,
    pub edges: Vec<FlowEdge>,
    pub clusters: Vec<FlowCluster>,
    pub title: String,
}

fn direction_of(word: &str) -> Option<Direction> {
    match word {
        "TB" | "TD" | "v" => Some(Direction::TB),
        "BT" | "^" => Some(Direction::BT),
        "LR" | ">" => Some(Direction::LR),
        "RL" | "<" => Some(Direction::RL),
        _ => None,
    }
}

/// A statement as characters (the parser's positions).
struct Chars {
    c: Vec<char>,
}

impl Chars {
    fn new(s: &str) -> Self {
        Self {
            c: s.chars().collect(),
        }
    }

    fn len(&self) -> usize {
        self.c.len()
    }

    fn at(&self, i: usize) -> char {
        self.c[i]
    }

    fn get(&self, i: usize) -> Option<char> {
        self.c.get(i).copied()
    }

    fn slice(&self, from: usize, to: usize) -> String {
        self.c[from..to].iter().collect()
    }

    fn rest(&self, from: usize) -> String {
        self.slice(from, self.len())
    }

    fn starts_with_at(&self, at: usize, s: &str) -> bool {
        (at..).zip(s.chars()).all(|(i, c)| self.get(i) == Some(c))
    }

    fn index_of(&self, c: char, from: usize) -> Option<usize> {
        (from..self.len()).find(|&i| self.c[i] == c)
    }

    fn skip_spaces(&self, i: &mut usize) {
        while *i < self.len() && qt::is_space(self.c[*i]) {
            *i += 1;
        }
    }
}

/// Does `s` start with keyword `kw` as a whole word?
fn starts_with_word(s: &str, kw: &str) -> bool {
    s.strip_prefix(kw)
        .is_some_and(|rest| rest.chars().next().is_none_or(qt::is_space))
}

/// A shape's opening bracket and the closers it takes.
struct Opener {
    open: &'static str,
    closers: &'static [(&'static str, NodeShape)],
}

/// The shapes' brackets, longest first.
const OPENERS: [Opener; 12] = [
    Opener {
        open: "(((",
        closers: &[(")))", NodeShape::DoubleCircle)],
    },
    Opener {
        open: "((",
        closers: &[("))", NodeShape::Circle)],
    },
    Opener {
        open: "([",
        closers: &[("])", NodeShape::Stadium)],
    },
    Opener {
        open: "[[",
        closers: &[("]]", NodeShape::Subroutine)],
    },
    Opener {
        open: "[(",
        closers: &[(")]", NodeShape::Cylinder)],
    },
    Opener {
        open: "[/",
        closers: &[
            ("/]", NodeShape::Parallelogram),
            ("\\]", NodeShape::Trapezoid),
        ],
    },
    Opener {
        open: "[\\",
        closers: &[
            ("\\]", NodeShape::ParallelogramAlt),
            ("/]", NodeShape::TrapezoidAlt),
        ],
    },
    Opener {
        open: "{{",
        closers: &[("}}", NodeShape::Hexagon)],
    },
    Opener {
        open: "[",
        closers: &[("]", NodeShape::Rect)],
    },
    Opener {
        open: "(",
        closers: &[(")", NodeShape::Rounded)],
    },
    Opener {
        open: "{",
        closers: &[("}", NodeShape::Rhombus)],
    },
    Opener {
        open: ">",
        closers: &[("]", NodeShape::Asymmetric)],
    },
];

/// The end of a shape's text: `text` where the text ends, `length` the closer's (with the spaces
/// before it after a quoted text).
struct ShapeEnd {
    text: usize,
    length: usize,
    shape: NodeShape,
}

/// The end of the text from `k` of a shape opened by `o`; `None` when it is not closed.
fn shape_end(s: &Chars, k: usize, o: &Opener) -> Option<ShapeEnd> {
    let mut q = k;
    s.skip_spaces(&mut q);
    if s.get(q) == Some('"') {
        // A quoted text: anything up to the next quote, then the closer.
        let end_quote = s.index_of('"', q + 1)?;
        let mut after = end_quote + 1;
        s.skip_spaces(&mut after);
        for &(closer, shape) in o.closers {
            if s.starts_with_at(after, closer) {
                return Some(ShapeEnd {
                    text: end_quote + 1,
                    length: after - end_quote - 1 + closer.chars().count(),
                    shape,
                });
            }
        }
        return None;
    }
    // The first closer, in one scan.
    for p in k..s.len() {
        for &(closer, shape) in o.closers {
            if s.starts_with_at(p, closer) {
                return Some(ShapeEnd {
                    text: p,
                    length: closer.chars().count(),
                    shape,
                });
            }
        }
    }
    None
}

/// Mermaid's `A@{ shape: … }` names of the shapes Brulion draws.
fn named_shape(name: &str) -> Option<NodeShape> {
    use NodeShape::*;
    Some(
        match brulion_util::unicode::to_lower(name.trim()).as_str() {
            "rect" | "rectangle" | "proc" | "process" => Rect,
            "rounded" | "event" => Rounded,
            "stadium" | "pill" | "terminal" => Stadium,
            "subproc" | "subprocess" | "subroutine" | "fr-rect" => Subroutine,
            "cyl" | "cylinder" | "db" | "database" => Cylinder,
            "circle" | "circ" => Circle,
            "dbl-circ" | "double-circle" => DoubleCircle,
            "diam" | "diamond" | "decision" | "question" => Rhombus,
            "hex" | "hexagon" | "prepare" => Hexagon,
            "lean-r" | "lean-right" | "in-out" => Parallelogram,
            "lean-l" | "lean-left" | "out-in" => ParallelogramAlt,
            "trap-b" | "trapezoid" | "priority" => Trapezoid,
            "trap-t" | "inv-trapezoid" | "manual" => TrapezoidAlt,
            "odd" => Asymmetric,
            _ => return None,
        },
    )
}

#[derive(Clone, Debug, Default)]
struct NodeRef {
    id: String,
    shape: Option<NodeShape>,
    label: Option<String>,
    classes: Vec<String>,
}

#[derive(Clone, Debug)]
struct LinkTok {
    stroke: LinkStroke,
    start: Head,
    end: Head,
    length: i32,
    label: String,
}

impl Default for LinkTok {
    fn default() -> Self {
        Self {
            stroke: LinkStroke::Solid,
            start: Head::None,
            end: Head::None,
            length: 1,
            label: String::new(),
        }
    }
}

/// `[\p{L}\p{N}_]` (PCRE2's Unicode properties, of whole characters).
fn letter_number_or_underscore(c: char) -> bool {
    use unicode_general_category::{GeneralCategory as G, get_general_category};
    c == '_'
        || matches!(
            get_general_category(c),
            G::UppercaseLetter
                | G::LowercaseLetter
                | G::TitlecaseLetter
                | G::ModifierLetter
                | G::OtherLetter
                | G::DecimalNumber
                | G::LetterNumber
                | G::OtherNumber
        )
}

/// A link's closing part found from `from` (the leftmost match of the C++ pattern): its start
/// and end. `dotted`: `(?<!\.)\.+-(?:>|[ox](?![\p{L}\p{N}_])|)`; else `body`'s
/// `b{2,}>|b{2,}[ox](?![\p{L}\p{N}_])|b{3,}`.
fn find_closing(s: &Chars, from: usize, dotted: bool, body: char) -> Option<(usize, usize)> {
    let head_after = |q: usize| -> Option<usize> {
        match s.get(q) {
            Some('>') => Some(q + 1),
            Some('o' | 'x') if !s.get(q + 1).is_some_and(letter_number_or_underscore) => {
                Some(q + 1)
            }
            _ => None,
        }
    };
    for p in from..s.len() {
        if dotted {
            if s.at(p) != '.' || (p > 0 && s.at(p - 1) == '.') {
                continue;
            }
            let mut q = p;
            while q < s.len() && s.at(q) == '.' {
                q += 1;
            }
            if s.get(q) != Some('-') {
                continue;
            }
            let after = q + 1;
            return Some((p, head_after(after).unwrap_or(after)));
        }
        let mut q = p;
        while q < s.len() && s.at(q) == body {
            q += 1;
        }
        let run = q - p;
        if run >= 2
            && let Some(end) = head_after(q)
        {
            return Some((p, end));
        }
        if run >= 3 {
            return Some((p, q));
        }
    }
    None
}

struct Parser {
    chart: Flowchart,
    ids: HashMap<String, i32>,
    stack: Vec<i32>,
    class_defs: HashMap<String, Style>,
    class_assigns: Vec<(String, String)>,
    styles: Vec<(String, Style)>,
    link_styles: Vec<(i32, Style)>,
    default_link_style: Style,
    in_acc_descr: bool,
    acc_descr_line: i32,
    line: i32,
}

type Step = Result<(), Error>;

impl Parser {
    fn run(mut self, source: &str) -> Result<Flowchart, Error> {
        let mut title = String::new();
        let st = statements(source, true, Some(&mut title));
        self.chart.title = title;
        let Some(h) = st.first() else {
            return Err(make_error(ErrorCode::Empty, 0, ""));
        };
        // The header: `graph TD`, `flowchart LR`, maybe more on the same line.
        {
            let s = Chars::new(&h.text);
            let word_end = |mut k: usize| {
                while k < s.len() && !qt::is_space(s.at(k)) {
                    k += 1;
                }
                k
            };
            let mut i = word_end(0);
            let word = s.slice(0, i);
            if word != "graph" && word != "flowchart" && word != "flowchart-elk" {
                return Err(make_error(ErrorCode::UnknownType, h.line, ""));
            }
            s.skip_spaces(&mut i);
            let j = word_end(i);
            if let Some(d) = direction_of(&s.slice(i, j)) {
                self.chart.direction = d;
                i = j;
                s.skip_spaces(&mut i);
            }
            if i < s.len() {
                self.statement(&Statement {
                    text: s.rest(i),
                    line: h.line,
                })?;
            }
        }
        for s in &st[1..] {
            self.statement(s)?;
        }
        if let Some(&c) = self.stack.last() {
            return Err(make_error(
                ErrorCode::UnclosedBlock,
                self.chart.clusters[c as usize].line,
                "",
            ));
        }
        if self.in_acc_descr {
            return Err(make_error(
                ErrorCode::UnclosedBlock,
                self.acc_descr_line,
                "",
            ));
        }
        self.finish();
        Ok(self.chart)
    }

    fn statement(&mut self, st: &Statement) -> Step {
        let s = st.text.as_str();
        self.line = st.line;
        if self.in_acc_descr {
            if s.contains('}') {
                self.in_acc_descr = false;
            }
            return Ok(());
        }
        if s == "end" {
            return self.end_cluster();
        }
        if starts_with_word(s, "subgraph") {
            return self.begin_cluster(s[8..].trim());
        }
        if starts_with_word(s, "direction") {
            let Some(d) = direction_of(s[9..].trim()) else {
                return Err(make_error(ErrorCode::Syntax, self.line, excerpt(s)));
            };
            match self.stack.last() {
                None => self.chart.direction = d,
                Some(&c) => self.chart.clusters[c as usize].direction = Some(d),
            }
            return Ok(());
        }
        if starts_with_word(s, "classDef") {
            return self.class_def(s[8..].trim());
        }
        if starts_with_word(s, "class") {
            return self.class_assign(s[5..].trim());
        }
        if starts_with_word(s, "style") {
            let rest = s[5..].trim();
            let Some(sp) = rest.find(' ') else {
                return Err(make_error(ErrorCode::Syntax, self.line, excerpt(s)));
            };
            self.styles
                .push((rest[..sp].to_owned(), parse_style(&rest[sp + 1..])));
            return Ok(());
        }
        if starts_with_word(s, "linkStyle") {
            return self.link_style(s[9..].trim());
        }
        // Interactions are never run: links, callbacks and tooltips are left out entirely.
        if starts_with_word(s, "click")
            || starts_with_word(s, "href")
            || starts_with_word(s, "callback")
        {
            return Ok(());
        }
        if s.starts_with("accTitle") && s[8..].trim().starts_with(':') {
            if self.chart.title.is_empty() {
                let colon = s.find(':').unwrap_or(0);
                self.chart.title = clean_label(&s[colon + 1..]);
            }
            return Ok(());
        }
        if let Some(rest) = s.strip_prefix("accDescr") {
            let rest = rest.trim();
            if rest.starts_with('{') && !rest.contains('}') {
                self.in_acc_descr = true;
                self.acc_descr_line = self.line;
            }
            if rest.starts_with('{') || rest.starts_with(':') {
                return Ok(());
            }
        }
        if starts_with_word(s, "title") {
            if self.chart.title.is_empty() {
                self.chart.title = clean_label(&s[5..]);
            }
            return Ok(());
        }
        self.chain(s)
    }

    fn begin_cluster(&mut self, rest: &str) -> Step {
        static ID_TITLE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#"^([^\t\n\x0B\x0C\r \[\]"]+)[\t\n\x0B\x0C\r ]*\[(.*)\]$"#)
                .expect("valid pattern")
        });
        if self.stack.len() >= limits::MAX_NESTING {
            return Err(make_error(ErrorCode::TooLarge, self.line, "nesting"));
        }
        if self.chart.clusters.len() >= limits::MAX_CLUSTERS {
            return Err(make_error(ErrorCode::TooLarge, self.line, "subgraphs"));
        }
        let mut c = FlowCluster {
            line: self.line,
            parent: self.stack.last().copied().unwrap_or(-1),
            ..FlowCluster::default()
        };
        let numbered = || format!("subGraph{}", self.chart.clusters.len());
        if rest.is_empty() {
            c.id = numbered();
        } else if let Some(m) = ID_TITLE.captures(rest) {
            c.id = m[1].to_owned();
            c.title = clean_label(&m[2]);
        } else if rest.starts_with('"') {
            if brulion_util::strings::utf16_len(rest) < 2 || !rest.ends_with('"') {
                return Err(make_error(ErrorCode::UnterminatedText, self.line, ""));
            }
            c.id = numbered();
            c.title = clean_label(rest);
        } else {
            c.id = rest.to_owned();
            c.title = clean_label(rest);
        }
        self.chart.clusters.push(c);
        self.stack.push(self.chart.clusters.len() as i32 - 1);
        Ok(())
    }

    fn end_cluster(&mut self) -> Step {
        if self.stack.pop().is_none() {
            return Err(make_error(ErrorCode::UnexpectedEnd, self.line, ""));
        }
        Ok(())
    }

    fn class_def(&mut self, rest: &str) -> Step {
        let Some(sp) = rest.find(' ') else {
            return Err(make_error(ErrorCode::Syntax, self.line, excerpt(rest)));
        };
        let style = parse_style(&rest[sp + 1..]);
        for name in rest[..sp].split(',') {
            self.class_defs
                .entry(name.trim().to_owned())
                .or_default()
                .merge(&style);
        }
        Ok(())
    }

    fn class_assign(&mut self, rest: &str) -> Step {
        let Some(sp) = rest.rfind(' ') else {
            return Err(make_error(ErrorCode::Syntax, self.line, excerpt(rest)));
        };
        let cls = rest[sp + 1..].trim().to_owned();
        for id in rest[..sp].split(',') {
            self.class_assigns.push((id.trim().to_owned(), cls.clone()));
        }
        Ok(())
    }

    fn link_style(&mut self, rest: &str) -> Step {
        static INTERPOLATE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^interpolate[\t\n\x0B\x0C\r ]+[^\t\n\x0B\x0C\r ]+[\t\n\x0B\x0C\r ]*")
                .expect("valid pattern")
        });
        let Some(sp) = rest.find(' ') else {
            return Err(make_error(ErrorCode::Syntax, self.line, excerpt(rest)));
        };
        let css = INTERPOLATE.replace(rest[sp + 1..].trim(), "").into_owned();
        let style = parse_style(&css);
        let which = &rest[..sp];
        if which == "default" {
            self.default_link_style.merge(&style);
            return Ok(());
        }
        for n in which.split(',') {
            let Some(index) = brulion_qt::string_to_i32(n.trim()).filter(|&i| i >= 0) else {
                return Err(make_error(ErrorCode::Syntax, self.line, excerpt(rest)));
            };
            self.link_styles.push((index, style.clone()));
        }
        Ok(())
    }

    /// A node: its id, then optionally `@{…}`, a shape with its text, `:::class`.
    fn node_ref(&mut self, s: &Chars, i: &mut usize) -> Result<Option<NodeRef>, Error> {
        static PROP: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#"(?-u:\b)([A-Za-z0-9_]+)[\t\n\x0B\x0C\r ]*:[\t\n\x0B\x0C\r ]*("(?:[^"\\]|\\.)*"|[^,]*)"#)
                .expect("valid pattern")
        });
        s.skip_spaces(i);
        let start = *i;
        // Letters, digits and `_`; `-` and `.` between them.
        let id_char = |k: usize| {
            is_id_char(s.at(k))
                || ((s.at(k) == '-' || s.at(k) == '.')
                    && k > start
                    && k + 1 < s.len()
                    && is_id_char(s.at(k + 1)))
        };
        while *i < s.len() && id_char(*i) {
            *i += 1;
        }
        if *i == start {
            return Ok(None);
        }
        let mut r = NodeRef {
            id: s.slice(start, *i),
            ..NodeRef::default()
        };
        // Mermaid 11's `A@{ shape: diam, label: "…" }`.
        if s.starts_with_at(*i, "@{") {
            let Some(close) = s.index_of('}', *i) else {
                return Err(make_error(ErrorCode::UnterminatedText, self.line, ""));
            };
            let props = s.slice(*i + 2, close);
            for m in PROP.captures_iter(&props) {
                match &m[1] {
                    "shape" => {
                        if let Some(shape) = named_shape(&m[2]) {
                            r.shape = Some(shape);
                        }
                    }
                    "label" => r.label = Some(clean_label(&m[2])),
                    _ => {}
                }
            }
            *i = close + 1;
        }
        // Spaces between the id and a bracket are allowed (not before `>`, a link's end).
        let mut j = *i;
        s.skip_spaces(&mut j);
        if let Some(o) = OPENERS
            .iter()
            .find(|op| s.starts_with_at(j, op.open) && (j == *i || op.open != ">"))
        {
            let k = j + o.open.chars().count();
            let Some(end) = shape_end(s, k, o) else {
                return Err(make_error(ErrorCode::UnterminatedText, self.line, ""));
            };
            r.shape = Some(end.shape);
            r.label = Some(clean_label(&s.slice(k, end.text)));
            *i = end.text + end.length;
        }
        while s.starts_with_at(*i, ":::") {
            *i += 3;
            let c0 = *i;
            while *i < s.len() && (is_id_char(s.at(*i)) || s.at(*i) == '-') {
                *i += 1;
            }
            if *i > c0 {
                r.classes.push(s.slice(c0, *i));
            }
        }
        Ok(Some(r))
    }

    /// The text of `-- text -->`: up to the closing part of the link.
    fn text_link(
        s: &Chars,
        j: &mut usize,
        dotted: bool,
        mut link: LinkTok,
        body: char,
    ) -> Option<LinkTok> {
        let (start, end) = find_closing(s, *j, dotted, body)?;
        if start == *j {
            return None;
        }
        link.label = clean_label(&s.slice(*j, start));
        let c = s.slice(start, end);
        if c.ends_with('>') {
            link.end = Head::Arrow;
        } else if c.ends_with('o') {
            link.end = Head::Circle;
        } else if c.ends_with('x') {
            link.end = Head::Cross;
        }
        let bodies = c.chars().filter(|&ch| ch == body).count() as i32;
        link.length = if link.stroke == LinkStroke::Dotted {
            bodies.max(1)
        } else {
            (if link.end == Head::None {
                bodies - 2
            } else {
                bodies - 1
            })
            .max(1)
        };
        *j = end;
        Some(link)
    }

    /// A link at `i` (spaces before it skipped).
    fn link(&mut self, s: &Chars, i: &mut usize) -> Result<Option<LinkTok>, Error> {
        let mut j = *i;
        s.skip_spaces(&mut j);
        let mut t = LinkTok::default();
        if s.get(j) == Some('<') {
            t.start = Head::Arrow;
            j += 1;
        } else if j + 1 < s.len()
            && matches!(s.at(j), 'o' | 'x')
            && matches!(s.at(j + 1), '-' | '=')
        {
            t.start = if s.at(j) == 'o' {
                Head::Circle
            } else {
                Head::Cross
            };
            j += 1;
        }
        if j >= s.len() {
            return Ok(None);
        }
        let end_head = |k: &mut usize| {
            if s.get(*k) == Some('>') {
                *k += 1;
                return Head::Arrow;
            }
            if let Some(c @ ('o' | 'x')) = s.get(*k)
                && (*k + 1 == s.len() || !is_id_char(s.at(*k + 1)))
            {
                *k += 1;
                return if c == 'o' { Head::Circle } else { Head::Cross };
            }
            Head::None
        };
        let run = |k: usize, c: char| {
            let mut n = 0;
            while k + n < s.len() && s.at(k + n) == c {
                n += 1;
            }
            n
        };
        let c = s.at(j);
        if c == '~' {
            let n = run(j, '~');
            if n < 3 {
                return Ok(None);
            }
            t.stroke = LinkStroke::Invisible;
            t.length = n as i32 - 2;
            j += n;
        } else if c == '-' && s.get(j + 1) == Some('.') {
            t.stroke = LinkStroke::Dotted;
            let dots = run(j + 1, '.');
            j += 1 + dots;
            if s.get(j) == Some('-') {
                j += 1;
                t.end = end_head(&mut j);
                t.length = dots as i32;
            } else {
                let Some(r) = Self::text_link(s, &mut j, true, t.clone(), '.') else {
                    return Ok(None);
                };
                t = r;
            }
        } else if c == '-' || c == '=' {
            let n = run(j, c);
            if n < 2 {
                return Ok(None);
            }
            t.stroke = if c == '=' {
                LinkStroke::Thick
            } else {
                LinkStroke::Solid
            };
            j += n;
            let h = end_head(&mut j);
            if h != Head::None {
                t.end = h;
                t.length = n as i32 - 1;
            } else if n >= 3 {
                t.length = n as i32 - 2;
            } else {
                let Some(r) = Self::text_link(s, &mut j, false, t.clone(), c) else {
                    return Err(make_error(
                        ErrorCode::Syntax,
                        self.line,
                        excerpt(s.rest(*i).trim()),
                    ));
                };
                t = r;
            }
        } else {
            return Ok(None);
        }
        // `-->|text|`
        let mut k = j;
        s.skip_spaces(&mut k);
        if s.get(k) == Some('|') {
            // A quoted label may hold `|`.
            let mut q = k + 1;
            s.skip_spaces(&mut q);
            let quote = if s.get(q) == Some('"') {
                s.index_of('"', q + 1)
            } else {
                None
            };
            let Some(close) = s.index_of('|', quote.map_or(k + 1, |q| q + 1)) else {
                return Err(make_error(ErrorCode::UnterminatedText, self.line, ""));
            };
            t.label = clean_label(&s.slice(k + 1, close));
            j = close + 1;
        }
        *i = j;
        Ok(Some(t))
    }

    fn group(&mut self, s: &Chars, i: &mut usize) -> Result<Option<Vec<i32>>, Error> {
        let mut out = Vec::new();
        while let Some(r) = self.node_ref(s, i)? {
            let n = self.touch(&r)?;
            out.push(n);
            let mut k = *i;
            s.skip_spaces(&mut k);
            if k >= s.len() || s.at(k) != '&' {
                return Ok(Some(out));
            }
            *i = k + 1;
        }
        Ok(if out.is_empty() { None } else { Some(out) })
    }

    fn chain(&mut self, text: &str) -> Step {
        let s = Chars::new(text);
        let mut i = 0;
        let Some(mut prev) = self.group(&s, &mut i)? else {
            return Err(make_error(ErrorCode::Syntax, self.line, excerpt(text)));
        };
        loop {
            s.skip_spaces(&mut i);
            if i >= s.len() {
                return Ok(());
            }
            let Some(l) = self.link(&s, &mut i)? else {
                return Err(make_error(
                    ErrorCode::Syntax,
                    self.line,
                    excerpt(&s.rest(i)),
                ));
            };
            let Some(next) = self.group(&s, &mut i)? else {
                return Err(make_error(ErrorCode::Syntax, self.line, excerpt(text)));
            };
            for &a in &prev {
                for &b in &next {
                    if self.chart.edges.len() >= limits::MAX_EDGES {
                        return Err(make_error(ErrorCode::TooLarge, self.line, "links"));
                    }
                    self.chart.edges.push(FlowEdge {
                        from: FlowEnd {
                            index: a,
                            cluster: false,
                        },
                        to: FlowEnd {
                            index: b,
                            cluster: false,
                        },
                        label: l.label.clone(),
                        stroke: l.stroke,
                        start_head: l.start,
                        end_head: l.end,
                        length: l.length.clamp(1, 10),
                        style: Style::new(),
                        line: self.line,
                    });
                }
            }
            prev = next;
        }
    }

    /// The node of `r` (made when new; its shape, label and classes set), in the subgraph being
    /// read when it is in none yet or in one around it.
    fn touch(&mut self, r: &NodeRef) -> Result<i32, Error> {
        let n = match self.ids.get(&r.id) {
            Some(&n) => n,
            None => {
                if self.chart.nodes.len() >= limits::MAX_NODES {
                    return Err(make_error(ErrorCode::TooLarge, self.line, "nodes"));
                }
                let n = self.chart.nodes.len() as i32;
                self.chart.nodes.push(FlowNode {
                    id: r.id.clone(),
                    label: cap_length(&r.id),
                    style: Style::new(),
                    cluster: -1,
                    line: self.line,
                    ..FlowNode::default()
                });
                self.ids.insert(r.id.clone(), n);
                n
            }
        };
        let clusters = &self.chart.clusters;
        let encloses = |outer: i32, inner: i32| {
            let mut k = inner;
            while k >= 0 {
                if k == outer {
                    return true;
                }
                k = clusters[k as usize].parent;
            }
            false
        };
        let in_cluster = self.stack.last().copied();
        let node = &mut self.chart.nodes[n as usize];
        if let Some(shape) = r.shape {
            node.shape = shape;
        }
        if let Some(label) = &r.label {
            node.label = label.clone();
        }
        node.defined = node.defined || r.shape.is_some() || r.label.is_some();
        node.classes.extend(r.classes.iter().cloned());
        if let Some(c) = in_cluster {
            // Moved into a deeper subgraph of the one it is in (or into one when it is in none).
            if node.cluster < 0 || (node.cluster != c && encloses(node.cluster, c)) {
                node.cluster = c;
            }
        }
        Ok(n)
    }

    /// Links to subgraphs, classes and styles.
    fn finish(&mut self) {
        let chart = &mut self.chart;
        let mut cluster_ids: HashMap<String, i32> = HashMap::new();
        for (c, cluster) in chart.clusters.iter().enumerate() {
            cluster_ids.insert(cluster.id.clone(), c as i32);
        }
        // A node named like a subgraph and never given a shape or label is that subgraph.
        let mut remap = vec![-1; chart.nodes.len()];
        let mut as_cluster = vec![-1; chart.nodes.len()];
        let mut kept: Vec<FlowNode> = Vec::new();
        for (n, node) in chart.nodes.iter().enumerate() {
            if let Some(&c) = cluster_ids.get(&node.id)
                && !node.defined
            {
                as_cluster[n] = c;
                chart.clusters[c as usize]
                    .classes
                    .extend(node.classes.iter().cloned());
                continue;
            }
            remap[n] = kept.len() as i32;
            kept.push(node.clone());
        }
        if kept.len() != chart.nodes.len() {
            let fix = |e: &mut FlowEnd| {
                let i = e.index as usize;
                if as_cluster[i] >= 0 {
                    *e = FlowEnd {
                        index: as_cluster[i],
                        cluster: true,
                    };
                } else {
                    e.index = remap[i];
                }
            };
            for e in &mut chart.edges {
                fix(&mut e.from);
                fix(&mut e.to);
            }
            chart.nodes = kept;
            self.ids.clear();
            for (n, node) in chart.nodes.iter().enumerate() {
                self.ids.insert(node.id.clone(), n as i32);
            }
        }
        for (id, cls) in &self.class_assigns {
            if let Some(&n) = self.ids.get(id) {
                chart.nodes[n as usize].classes.push(cls.clone());
            } else if let Some(&c) = cluster_ids.get(id) {
                chart.clusters[c as usize].classes.push(cls.clone());
            }
        }
        let class_defs = &self.class_defs;
        let class_style = |mut s: Style, classes: &[String]| {
            for cls in classes {
                s.merge(&class_defs.get(cls).cloned().unwrap_or_else(Style::new));
            }
            s
        };
        let defaults = class_defs
            .get("default")
            .cloned()
            .unwrap_or_else(Style::new);
        for node in &mut chart.nodes {
            node.style = class_style(defaults.clone(), &node.classes);
        }
        for c in &mut chart.clusters {
            c.style = class_style(Style::new(), &c.classes);
        }
        for (id, style) in &self.styles {
            if let Some(&n) = self.ids.get(id) {
                chart.nodes[n as usize].style.merge(style);
            } else if let Some(&c) = cluster_ids.get(id) {
                chart.clusters[c as usize].style.merge(style);
            }
        }
        for e in &mut chart.edges {
            e.style = self.default_link_style.clone();
        }
        for (index, style) in &self.link_styles {
            if let Some(e) = usize::try_from(*index)
                .ok()
                .and_then(|i| chart.edges.get_mut(i))
            {
                e.style.merge(style);
            }
        }
    }
}

pub(crate) fn parse_flowchart(source: &str) -> Result<Flowchart, Error> {
    Parser {
        chart: Flowchart::default(),
        ids: HashMap::new(),
        stack: Vec::new(),
        class_defs: HashMap::new(),
        class_assigns: Vec::new(),
        styles: Vec::new(),
        link_styles: Vec::new(),
        default_link_style: Style::new(),
        in_acc_descr: false,
        acc_descr_line: 0,
        line: 0,
    }
    .run(source)
}

// ---- the layout -----------------------------------------------------------------------------------

const MARGIN: f64 = 8.0;
const CLUSTER_PAD: f64 = 14.0;

fn cylinder_ry(width: f64, height: f64) -> f64 {
    (6.0 + width * 0.04).min(height * 0.16)
}

fn flatten(path: &[PathOp]) -> Vec<PointF> {
    let mut out = Vec::new();
    let mut cur = PointF::default();
    for op in path {
        match op.kind {
            PathOpKind::Move => {
                if !out.is_empty() {
                    return out; // the first subpath only
                }
                out.push(op.p);
                cur = op.p;
            }
            PathOpKind::Line => {
                out.push(op.p);
                cur = op.p;
            }
            PathOpKind::Cubic => {
                for i in 1..=8 {
                    let t = f64::from(i) / 8.0;
                    let u = 1.0 - t;
                    out.push(
                        cur * (u * u * u)
                            + op.c1 * (3.0 * u * u * t)
                            + op.c2 * (3.0 * u * t * t)
                            + op.p * (t * t * t),
                    );
                }
                cur = op.p;
            }
            PathOpKind::Close => return out,
        }
    }
    out
}

fn is_horizontal(d: Direction) -> bool {
    d == Direction::LR || d == Direction::RL
}

/// A curve through `pts` bending along the main axis (vertical: TB/BT).
fn bump_curve(pts: &[PointF], vertical: bool) -> Vec<PathOp> {
    let mut p = Vec::with_capacity(pts.len());
    p.push(PathOp::move_to(pts[0]));
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (c1, c2) = if vertical {
            let my = (a.y + b.y) / 2.0;
            (PointF::new(a.x, my), PointF::new(b.x, my))
        } else {
            let mx = (a.x + b.x) / 2.0;
            (PointF::new(mx, a.y), PointF::new(mx, b.y))
        };
        p.push(PathOp::cubic_to(c1, c2, b));
    }
    p
}

fn line_width_of(e: &FlowEdge) -> f64 {
    if e.style.stroke_width >= 0.0 {
        return e.style.stroke_width.max(0.5);
    }
    if e.stroke == LinkStroke::Thick {
        3.2
    } else {
        1.5
    }
}

/// How many subgraphs subgraph `c` is inside.
fn depth_of(chart: &Flowchart, c: usize) -> i32 {
    let mut d = 0;
    let mut p = chart.clusters[c].parent;
    while p >= 0 {
        d += 1;
        p = chart.clusters[p as usize].parent;
    }
    d
}

/// The rectangle of `size` centred on `center`.
fn centered(center: PointF, size: SizeF) -> RectF {
    RectF::from_point_size(
        center - PointF::new(size.width / 2.0, size.height / 2.0),
        size,
    )
}

/// A style's colour `color` when it has one, else the theme's `role`.
fn paint_of(color: &str, role: Role) -> Paint {
    if color.is_empty() {
        Paint::role(role)
    } else {
        Paint {
            role: Role::None,
            color: color.to_owned(),
        }
    }
}

/// A label's colour: the style's `color`, else one readable on its `fill`, else the theme's
/// `role`.
fn text_paint(style: &Style, role: Role) -> Paint {
    if !style.color.is_empty() {
        return Paint {
            role: Role::None,
            color: style.color.clone(),
        };
    }
    if !style.fill.is_empty() {
        return Paint {
            role: Role::None,
            color: text_on(&style.fill, "#1f2430", "#f3f1ec"),
        };
    }
    Paint::role(role)
}

/// The size of a node of `shape` around text of `text` (padding included).
pub(crate) fn shape_size(shape: NodeShape, text: SizeF, fs: f64) -> SizeF {
    let pad_x = fs * 1.1;
    let pad_y = fs * 0.65;
    let (tw, th) = (text.width, text.height);
    let w = tw + 2.0 * pad_x;
    let h = th + 2.0 * pad_y;
    use NodeShape::*;
    match shape {
        Rect | Rounded => SizeF::new(w, h),
        Stadium => SizeF::new(w + h * 0.5, h),
        Subroutine => SizeF::new(w + 16.0, h),
        Cylinder => {
            let ry = 6.0 + w * 0.04;
            let total = h + 2.0 * ry;
            if ry <= total * 0.16 {
                SizeF::new(w, total)
            } else {
                SizeF::new(w, h / (1.0 - 2.0 * 0.16))
            }
        }
        Circle => {
            let d = tw.max(th) + 2.0 * pad_y * 1.4;
            SizeF::new(d, d)
        }
        DoubleCircle => {
            let d = tw.max(th) + 2.0 * pad_y * 1.4 + 10.0;
            SizeF::new(d, d)
        }
        Asymmetric => SizeF::new(w + h * 0.25, h),
        Rhombus => {
            let s = tw + th + fs * 2.2;
            SizeF::new(s, s)
        }
        Hexagon | Parallelogram | ParallelogramAlt | Trapezoid | TrapezoidAlt => {
            SizeF::new(w + h * 0.5, h)
        }
    }
}

/// The path drawing `shape` in `r` (outline; `decorations`: the inner lines of a subroutine, the
/// top of a cylinder, the inner circle of a double circle).
pub(crate) fn shape_path(
    shape: NodeShape,
    r: &RectF,
    decorations: Option<&mut Vec<PathOp>>,
) -> Vec<PathOp> {
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    let (cx, cy, h) = (r.center().x, r.center().y, r.height);
    let k = h * 0.5;
    let q = h * 0.25; // the slants; the flag's notch and the hexagon's points
    let p = |x: f64, y: f64| PointF::new(x, y);
    use NodeShape::*;
    match shape {
        Rect => rect_path(r),
        Rounded => rounded_rect_path(r, 6.0f64.min(h / 4.0)),
        Stadium => rounded_rect_path(r, h / 2.0),
        Subroutine => {
            if let Some(d) = decorations {
                d.push(PathOp::move_to(p(l + 8.0, t)));
                d.push(PathOp::line_to(p(l + 8.0, b)));
                d.push(PathOp::move_to(p(rt - 8.0, t)));
                d.push(PathOp::line_to(p(rt - 8.0, b)));
            }
            rect_path(r)
        }
        Cylinder => {
            let rx = r.width / 2.0;
            let ry = cylinder_ry(r.width, h);
            let mut path = vec![PathOp::move_to(p(l, t + ry)), PathOp::line_to(p(l, b - ry))];
            append_arc(&mut path, p(cx, b - ry), rx, ry, PI, 0.0);
            path.push(PathOp::line_to(p(rt, t + ry)));
            append_arc(&mut path, p(cx, t + ry), rx, ry, 0.0, -PI);
            path.push(PathOp::close());
            if let Some(d) = decorations {
                d.push(PathOp::move_to(p(l, t + ry)));
                append_arc(d, p(cx, t + ry), rx, ry, PI, 0.0);
            }
            path
        }
        Circle => ellipse_path(r.center(), r.width / 2.0, h / 2.0),
        DoubleCircle => {
            if let Some(d) = decorations {
                d.extend(ellipse_path(r.center(), r.width / 2.0 - 5.0, h / 2.0 - 5.0));
            }
            ellipse_path(r.center(), r.width / 2.0, h / 2.0)
        }
        Asymmetric => polygon_path(&[p(l, t), p(rt, t), p(rt, b), p(l, b), p(l + q, cy)]),
        Rhombus => polygon_path(&[p(cx, t), p(rt, cy), p(cx, b), p(l, cy)]),
        Hexagon => polygon_path(&[
            p(l, cy),
            p(l + q, t),
            p(rt - q, t),
            p(rt, cy),
            p(rt - q, b),
            p(l + q, b),
        ]),
        Parallelogram => polygon_path(&[p(l + k, t), p(rt, t), p(rt - k, b), p(l, b)]),
        ParallelogramAlt => polygon_path(&[p(l, t), p(rt - k, t), p(rt, b), p(l + k, b)]),
        Trapezoid => polygon_path(&[p(l + k, t), p(rt - k, t), p(rt, b), p(l, b)]),
        TrapezoidAlt => polygon_path(&[p(l, t), p(rt, t), p(rt - k, b), p(l + k, b)]),
    }
}

/// The outline of `shape` in `r` as a polygon (curves flattened) — where links end.
pub(crate) fn shape_outline(shape: NodeShape, r: &RectF) -> Vec<PointF> {
    flatten(&shape_path(shape, r, None))
}

/// The point where the line from `inside` towards `outside` leaves `outline` (`inside` if none).
pub(crate) fn outline_exit(outline: &[PointF], inside: PointF, outside: PointF) -> PointF {
    let d = outside - inside;
    let mut best = f64::MAX;
    for i in 0..outline.len() {
        let a = outline[i];
        let b = outline[(i + 1) % outline.len()];
        let e = b - a;
        let den = d.x * e.y - d.y * e.x;
        if den.abs() < 1e-12 {
            continue;
        }
        let w = a - inside;
        let t = (w.x * e.y - w.y * e.x) / den;
        let u = (w.x * d.y - w.y * d.x) / den;
        if t > 1e-9 && (-1e-9..=1.0 + 1e-9).contains(&u) {
            best = best.min(t);
        }
    }
    if best == f64::MAX {
        inside
    } else {
        inside + d * best
    }
}

/// A link as laid out.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LayoutEdge {
    /// False: invisible or impossible (a subgraph to its own member).
    pub drawn: bool,
    /// The curve (Move, Cubic…).
    pub path: Vec<PathOp>,
    /// The ends on the shapes' outlines (the heads' tips).
    pub start: PointF,
    pub end: PointF,
    /// Where the curve itself starts and ends (under the heads).
    pub line_start: PointF,
    pub line_end: PointF,
    /// The curve's direction arriving at `start` / `end` (unit).
    pub start_dir: PointF,
    pub end_dir: PointF,
    /// The line's width.
    pub width: f64,
    /// The label's box (empty: no label).
    pub label: RectF,
    pub label_text: TextBlock,
}

impl Default for LayoutEdge {
    fn default() -> Self {
        Self {
            drawn: false,
            path: Vec::new(),
            start: PointF::default(),
            end: PointF::default(),
            line_start: PointF::default(),
            line_end: PointF::default(),
            start_dir: PointF::default(),
            end_dir: PointF::default(),
            width: 1.5,
            label: RectF::default(),
            label_text: TextBlock::default(),
        }
    }
}

/// Where everything of a flowchart is drawn (scene coordinates).
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct FlowLayout {
    pub size: SizeF,
    /// Per node: its shape's bounds.
    pub nodes: Vec<RectF>,
    pub node_text: Vec<TextBlock>,
    /// Per cluster: its frame.
    pub clusters: Vec<RectF>,
    pub cluster_text: Vec<TextBlock>,
    pub edges: Vec<LayoutEdge>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct Child {
    cluster: bool,
    index: usize,
    line: i32,
}

pub(crate) fn layout_flowchart(chart: &Flowchart, m: &Metrics) -> Result<FlowLayout, Error> {
    let fs = m.font_size;
    let label_max = fs * 15.0;
    let mut out = FlowLayout::default();
    let (n_count, c_count, e_count) = (chart.nodes.len(), chart.clusters.len(), chart.edges.len());
    let mut node_size = Vec::with_capacity(n_count);
    for node in &chart.nodes {
        let t = layout_text(m, &node.label, fs, node.style.bold, label_max);
        node_size.push(shape_size(node.shape, t.size, fs));
        out.node_text.push(t);
    }
    for c in &chart.clusters {
        out.cluster_text
            .push(layout_text(m, &c.title, fs, false, label_max * 1.5));
    }
    let cluster_text = out.cluster_text.clone();
    let title_space = |c: usize| {
        if chart.clusters[c].title.is_empty() {
            0.0
        } else {
            cluster_text[c].size.height + 4.0
        }
    };

    // The items of each level (index c + 1; 0 the whole chart), in the order they are written.
    let mut children: Vec<Vec<Child>> = vec![Vec::new(); c_count + 1];
    for (n, node) in chart.nodes.iter().enumerate() {
        children[(node.cluster + 1) as usize].push(Child {
            cluster: false,
            index: n,
            line: node.line,
        });
    }
    for (c, cluster) in chart.clusters.iter().enumerate() {
        children[(cluster.parent + 1) as usize].push(Child {
            cluster: true,
            index: c,
            line: cluster.line,
        });
    }
    for list in &mut children {
        list.sort_by_key(|k| k.line); // (stable)
    }
    let direction_of = |mut c: i32| {
        while c >= 0 {
            if let Some(d) = chart.clusters[c as usize].direction {
                return d;
            }
            c = chart.clusters[c as usize].parent;
        }
        chart.direction
    };

    // Each link's level (the innermost subgraph holding both ends) and the items it joins there.
    let chain_of = |end: FlowEnd| {
        let mut chain = Vec::new();
        let mut c = if end.cluster {
            end.index
        } else {
            chart.nodes[end.index as usize].cluster
        };
        while c >= 0 {
            chain.insert(0, c);
            c = chart.clusters[c as usize].parent;
        }
        chain
    };
    #[derive(Clone, Copy, Default)]
    struct Link {
        valid: bool,
        level: i32,
        from: Child,
        to: Child,
    }
    let mut links = vec![
        Link {
            level: -1,
            ..Link::default()
        };
        e_count
    ];
    let mut loops: Vec<Vec<usize>> = vec![Vec::new(); n_count];
    for (e, edge) in chart.edges.iter().enumerate() {
        let a = chain_of(edge.from);
        let b = chain_of(edge.to);
        let mut p = 0;
        while p < a.len() && p < b.len() && a[p] == b[p] {
            p += 1;
        }
        let k = &mut links[e];
        k.level = if p > 0 { a[p - 1] } else { -1 };
        let item = |end: FlowEnd, chain: &[i32]| -> Option<Child> {
            if p < chain.len() {
                return Some(Child {
                    cluster: true,
                    index: chain[p] as usize,
                    line: 0,
                });
            }
            if end.cluster {
                return None; // a subgraph linked to something inside it
            }
            Some(Child {
                cluster: false,
                index: end.index as usize,
                line: 0,
            })
        };
        let (Some(f), Some(t)) = (item(edge.from, &a), item(edge.to, &b)) else {
            continue;
        };
        if !edge.from.cluster && !edge.to.cluster && edge.from.index == edge.to.index {
            loops[edge.from.index as usize].push(e);
            continue;
        }
        k.valid = true;
        k.from = f;
        k.to = t;
    }
    out.edges = vec![LayoutEdge::default(); e_count];
    for (e, edge) in chart.edges.iter().enumerate() {
        if !edge.label.is_empty() {
            out.edges[e].label_text = layout_text(m, &edge.label, fs * 0.93, false, label_max);
        }
    }
    let label_boxes: Vec<SizeF> = out
        .edges
        .iter()
        .map(|g| {
            SizeF::new(
                g.label_text.size.width + 10.0,
                g.label_text.size.height + 4.0,
            )
        })
        .collect();
    let label_box = |e: usize| label_boxes[e];
    // Room for self-loops beside their node (right of it; below it in LR / RL levels).
    let loop_room = |n: usize, horizontal: bool| {
        if loops[n].is_empty() {
            return 0.0;
        }
        let mut label: f64 = 0.0;
        for &e in &loops[n] {
            if !chart.edges[e].label.is_empty() {
                label = label.max(if horizontal {
                    label_box(e).height
                } else {
                    label_box(e).width
                });
            }
        }
        22.0 + 8.0 * (loops[n].len() - 1) as f64 + label + 4.0
    };

    // Levels from the innermost out.
    let mut node_rel = vec![PointF::default(); n_count];
    let mut cluster_rel = vec![PointF::default(); c_count];
    let mut cluster_size = vec![SizeF::default(); c_count];
    let mut content_size = vec![SizeF::default(); c_count + 1];
    let mut bends_rel: Vec<Vec<PointF>> = vec![Vec::new(); e_count];
    let mut label_rel: Vec<Option<PointF>> = vec![None; e_count];
    let mut levels: Vec<i32> = (0..c_count as i32).collect();
    levels.sort_by_key(|&c| std::cmp::Reverse(depth_of(chart, c as usize))); // (stable)
    levels.push(-1);
    let mut layout_nodes = 0usize;
    for &c in &levels {
        let items = &children[(c + 1) as usize];
        let dir = direction_of(c);
        let horizontal = is_horizontal(dir);
        let mut ln: Vec<LayerNode> = Vec::new();
        let mut local: HashMap<(bool, usize), usize> = HashMap::new();
        for k in items {
            let s = if k.cluster {
                cluster_size[k.index]
            } else {
                node_size[k.index]
            };
            let mut node = LayerNode {
                width: if horizontal { s.height } else { s.width },
                height: if horizontal { s.width } else { s.height },
                extra_after: if k.cluster {
                    0.0
                } else {
                    loop_room(k.index, horizontal)
                },
            };
            // A loop's label beside the node stays within the node's rank.
            if !k.cluster {
                for &e in &loops[k.index] {
                    if !chart.edges[e].label.is_empty() {
                        let side = if horizontal {
                            label_box(e).width
                        } else {
                            label_box(e).height
                        };
                        node.height = node.height.max(side + 4.0);
                    }
                }
            }
            local.insert((k.cluster, k.index), ln.len());
            ln.push(node);
        }
        let mut le: Vec<LayerEdge> = Vec::new();
        let mut le_edge: Vec<usize> = Vec::new();
        #[allow(
            clippy::needless_range_loop,
            reason = "links and chart edges side by side"
        )]
        for e in 0..e_count {
            if !links[e].valid || links[e].level != c {
                continue;
            }
            let from = local
                .get(&(links[e].from.cluster, links[e].from.index))
                .copied();
            let to = local
                .get(&(links[e].to.cluster, links[e].to.index))
                .copied();
            let (Some(from), Some(to)) = (from, to) else {
                links[e].valid = false;
                continue;
            };
            if from == to {
                links[e].valid = false;
                continue;
            }
            let mut label = SizeF::default();
            if !chart.edges[e].label.is_empty() {
                let s = label_box(e);
                label = if horizontal {
                    SizeF::new(s.height, s.width)
                } else {
                    s
                };
            }
            le.push(LayerEdge {
                from,
                to,
                min_length: chart.edges[e].length,
                label,
            });
            le_edge.push(e);
        }
        let mut options = LayerOptions {
            max_nodes: limits::MAX_LAYOUT_NODES.saturating_sub(layout_nodes),
            ..LayerOptions::default()
        };
        if horizontal {
            options.node_sep = 28.0;
            options.rank_sep = 56.0;
        }
        let Some(result) = layered(&ln, &le, &options) else {
            return Err(make_error(ErrorCode::TooLarge, 0, "layout"));
        };
        layout_nodes += ln.len();
        for bends in &result.bends {
            layout_nodes += bends.len();
        }
        let (w, h) = (result.size.width, result.size.height);
        let turn = |p: PointF| match dir {
            Direction::TB => p,
            Direction::BT => PointF::new(p.x, h - p.y),
            Direction::LR => PointF::new(p.y, p.x),
            Direction::RL => PointF::new(h - p.y, p.x),
        };
        let content = if items.is_empty() {
            SizeF::new(0.0, 0.0)
        } else if horizontal {
            SizeF::new(h, w)
        } else {
            SizeF::new(w, h)
        };
        content_size[(c + 1) as usize] = content;
        for (i, k) in items.iter().enumerate() {
            let p = turn(result.centers[i]);
            if k.cluster {
                cluster_rel[k.index] = p;
            } else {
                node_rel[k.index] = p;
            }
        }
        for (i, &e) in le_edge.iter().enumerate() {
            for &p in &result.bends[i] {
                bends_rel[e].push(turn(p));
            }
            if let Some(l) = result.labels[i] {
                label_rel[e] = Some(turn(l));
            }
        }
        if c >= 0 {
            let cu = c as usize;
            let w = content.width.max(cluster_text[cu].size.width) + 2.0 * CLUSTER_PAD;
            let h = content.height + 2.0 * CLUSTER_PAD + title_space(cu);
            cluster_size[cu] = SizeF::new(
                w.max(2.0 * CLUSTER_PAD + 20.0),
                h.max(2.0 * CLUSTER_PAD + 10.0),
            );
        }
    }

    // Absolute positions, from the outside in.
    let title = layout_text(m, &chart.title, fs * 1.15, true, 0.0);
    let title_h = if chart.title.is_empty() {
        0.0
    } else {
        title.size.height + 8.0
    };
    let root = content_size[0];
    let width = root.width.max(if chart.title.is_empty() {
        0.0
    } else {
        title.size.width
    }) + 2.0 * MARGIN;
    let mut origin = vec![PointF::default(); c_count + 1];
    origin[0] = PointF::new((width - root.width) / 2.0, MARGIN + title_h);
    out.clusters = vec![RectF::default(); c_count];
    // The subgraphs, the outer ones first: `levels` reversed, without the whole chart.
    for &c in levels.iter().rev().skip(1) {
        let cu = c as usize;
        let r = centered(
            origin[(chart.clusters[cu].parent + 1) as usize] + cluster_rel[cu],
            cluster_size[cu],
        );
        out.clusters[cu] = r;
        origin[cu + 1] = PointF::new(
            r.left() + (r.width - content_size[cu + 1].width) / 2.0,
            r.top() + CLUSTER_PAD + title_space(cu),
        );
    }
    out.nodes = (0..n_count)
        .map(|n| {
            centered(
                origin[(chart.nodes[n].cluster + 1) as usize] + node_rel[n],
                node_size[n],
            )
        })
        .collect();
    out.size = SizeF::new(width, root.height + 2.0 * MARGIN + title_h);

    // Links.
    let bounds_of = |out: &FlowLayout, end: FlowEnd| {
        if end.cluster {
            out.clusters[end.index as usize]
        } else {
            out.nodes[end.index as usize]
        }
    };
    let outline_of = |out: &FlowLayout, end: FlowEnd| {
        let shape = if end.cluster {
            NodeShape::Rect
        } else {
            chart.nodes[end.index as usize].shape
        };
        shape_outline(shape, &bounds_of(out, end))
    };
    for (e, edge) in chart.edges.iter().enumerate() {
        out.edges[e].width = line_width_of(edge);
        if !links[e].valid {
            continue;
        }
        let o = origin[(links[e].level + 1) as usize];
        let a = bounds_of(&out, edge.from).center();
        let b = bounds_of(&out, edge.to).center();
        let mut pts = Vec::with_capacity(bends_rel[e].len() + 2);
        pts.push(a);
        for &p in &bends_rel[e] {
            pts.push(o + p);
        }
        pts.push(b);
        let last = pts.len() - 1;
        pts[0] = outline_exit(&outline_of(&out, edge.from), a, pts[1]);
        pts[last] = outline_exit(&outline_of(&out, edge.to), b, pts[last - 1]);
        let g = &mut out.edges[e];
        g.drawn = edge.stroke != LinkStroke::Invisible;
        g.path = bump_curve(&pts, !is_horizontal(direction_of(links[e].level)));
        g.start = pts[0];
        g.end = pts[last];
        g.start_dir = unit_vector(
            g.path[1].c1,
            g.start,
            unit_vector(pts[1], pts[0], PointF::new(0.0, 1.0)),
        );
        g.end_dir = unit_vector(
            g.path[g.path.len() - 1].c2,
            g.end,
            unit_vector(pts[last - 1], pts[last], PointF::new(0.0, 1.0)),
        );
        g.line_start = g.start - g.start_dir * head_inset(edge.start_head, g.width);
        g.line_end = g.end - g.end_dir * head_inset(edge.end_head, g.width);
        g.path[0].p = g.line_start;
        let n = g.path.len();
        g.path[n - 1].p = g.line_end;
        if let Some(l) = label_rel[e] {
            g.label = centered(o + l, label_box(e));
        }
    }
    // Self-loops beside their node.
    for (n, self_loops) in loops.iter().enumerate() {
        if self_loops.is_empty() {
            continue;
        }
        let horizontal = is_horizontal(direction_of(chart.nodes[n].cluster));
        let r = out.nodes[n];
        let c = r.center();
        let outline = shape_outline(chart.nodes[n].shape, &r);
        for (k, &e) in self_loops.iter().enumerate() {
            let edge = &chart.edges[e];
            let g = &mut out.edges[e];
            g.drawn = edge.stroke != LinkStroke::Invisible;
            let reach = 20.0 + 8.0 * k as f64;
            let (p0, p1, c1, c2);
            if !horizontal {
                let dy = (r.height / 4.0).min(10.0);
                p0 = outline_exit(&outline, c, c + PointF::new(r.width, -dy * 2.0));
                p1 = outline_exit(&outline, c, c + PointF::new(r.width, dy * 2.0));
                let x = p0.x.max(p1.x) + reach;
                c1 = PointF::new(x, p0.y - reach * 0.4);
                c2 = PointF::new(x, p1.y + reach * 0.4);
            } else {
                let dx = (r.width / 4.0).min(10.0);
                p0 = outline_exit(&outline, c, c + PointF::new(-dx * 2.0, r.height));
                p1 = outline_exit(&outline, c, c + PointF::new(dx * 2.0, r.height));
                let y = p0.y.max(p1.y) + reach;
                c1 = PointF::new(p0.x - reach * 0.4, y);
                c2 = PointF::new(p1.x + reach * 0.4, y);
            }
            g.start = p0;
            g.end = p1;
            g.start_dir = unit_vector(c1, p0, PointF::new(0.0, 1.0));
            g.end_dir = unit_vector(c2, p1, PointF::new(0.0, 1.0));
            g.line_start = p0 - g.start_dir * head_inset(edge.start_head, g.width);
            g.line_end = p1 - g.end_dir * head_inset(edge.end_head, g.width);
            g.path = vec![
                PathOp::move_to(g.line_start),
                PathOp::cubic_to(c1, c2, g.line_end),
            ];
            if !edge.label.is_empty() {
                let s = label_box(e);
                let at = if horizontal {
                    PointF::new(c.x - s.width / 2.0, c1.y - reach * 0.25 + 2.0)
                } else {
                    PointF::new(c1.x - reach * 0.25 + 2.0, c.y - s.height / 2.0)
                };
                g.label = RectF::from_point_size(at, s);
            }
        }
    }
    Ok(out)
}

/// `QRectF::isEmpty()`.
fn rect_is_empty(r: &RectF) -> bool {
    r.width <= 0.0 || r.height <= 0.0
}

pub(crate) fn draw_flowchart(chart: &Flowchart, l: &FlowLayout, m: &Metrics) -> Scene {
    let mut scene = Scene {
        size: l.size,
        title: chart.title.clone(),
        ..Scene::default()
    };
    let items = &mut scene.items;
    let fs = m.font_size;
    if !chart.title.is_empty() {
        let t = layout_text(m, &chart.title, fs * 1.15, true, 0.0);
        items.push(text_item(
            &t,
            RectF::new(0.0, MARGIN, l.size.width, t.size.height),
            Paint::role(Role::Title),
            Align::HCenter,
        ));
    }
    // Subgraphs, the outer ones first.
    let mut order: Vec<usize> = (0..chart.clusters.len()).collect();
    order.sort_by_key(|&c| depth_of(chart, c)); // (stable)
    let mut titles: Vec<Item> = Vec::new();
    for c in order {
        let cl = &chart.clusters[c];
        let r = l.clusters[c];
        let fill = paint_of(&cl.style.fill, Role::ClusterFill);
        let stroke = paint_of(&cl.style.stroke, Role::ClusterStroke);
        let width = if cl.style.stroke_width >= 0.0 {
            cl.style.stroke_width
        } else {
            1.0
        };
        items.push(path_item(
            rounded_rect_path(&r, 4.0),
            fill.clone(),
            stroke,
            width,
            cl.style.dash.unwrap_or(Dash::Solid),
        ));
        if !cl.title.is_empty() {
            let t = &l.cluster_text[c];
            // Over the links entering the subgraph, on its own fill.
            let w = (t.size.width + 8.0).min(r.width - 2.0);
            let mut title = text_item(
                t,
                RectF::new(
                    r.center().x - w / 2.0,
                    r.top() + CLUSTER_PAD - 4.0,
                    w,
                    t.size.height,
                ),
                text_paint(&cl.style, Role::ClusterText),
                Align::HCenter,
            );
            title.background = fill;
            titles.push(title);
        }
    }
    // Links, then their labels.
    let mut labels: Vec<Item> = Vec::new();
    for (e, edge) in chart.edges.iter().enumerate() {
        let g = &l.edges[e];
        if !g.drawn {
            continue;
        }
        let color = paint_of(&edge.style.stroke, Role::Line);
        let dash = edge
            .style
            .dash
            .unwrap_or(if edge.stroke == LinkStroke::Dotted {
                Dash::Dotted
            } else {
                Dash::Solid
            });
        items.push(path_item(
            g.path.clone(),
            Paint::default(),
            color.clone(),
            g.width,
            dash,
        ));
        add_head(
            items,
            edge.end_head,
            g.end,
            g.end_dir,
            color.clone(),
            g.width,
        );
        add_head(items, edge.start_head, g.start, g.start_dir, color, g.width);
        if !rect_is_empty(&g.label) {
            let mut t = text_item(
                &g.label_text,
                g.label,
                paint_of(&edge.style.color, Role::LineText),
                Align::HCenter,
            );
            t.background = Paint::role(Role::LabelBackground);
            labels.push(t);
        }
    }
    items.extend(labels);
    items.extend(titles);
    // Nodes.
    for (n, node) in chart.nodes.iter().enumerate() {
        let r = l.nodes[n];
        let st = &node.style;
        let fill = paint_of(&st.fill, Role::NodeFill);
        let stroke = paint_of(&st.stroke, Role::NodeStroke);
        let width = if st.stroke_width >= 0.0 {
            st.stroke_width
        } else {
            1.2
        };
        let mut deco = Vec::new();
        items.push(path_item(
            shape_path(node.shape, &r, Some(&mut deco)),
            fill,
            stroke.clone(),
            width,
            st.dash.unwrap_or(Dash::Solid),
        ));
        if !deco.is_empty() {
            items.push(path_item(
                deco,
                Paint::default(),
                stroke,
                width,
                Dash::Solid,
            ));
        }
        let mut b = r;
        if node.shape == NodeShape::Cylinder {
            let top = r.top() + cylinder_ry(r.width, r.height);
            b.height = r.bottom() - top;
            b.y = top;
        } else if node.shape == NodeShape::Asymmetric {
            let left = r.left() + r.height * 0.25;
            b.width = r.right() - left;
            b.x = left;
        }
        items.push(text_item(
            &l.node_text[n],
            b,
            text_paint(st, Role::NodeText),
            Align::HCenter,
        ));
    }
    scene
}
