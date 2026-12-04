//! Sequence diagrams (docs/SYNTAX.md §11 "Mermaid diagrams"): participants and actors (`as`
//! aliases, named by their first message too), messages with every Mermaid arrow, activations
//! (`+`/`-`, activate/deactivate), notes, blocks (loop, alt/else, opt, par/and, critical/option,
//! break, rect), boxes, autonumber, title. Participants on top and again at the bottom, lifelines
//! between.

use crate::common::{
    Head, Statement, TextBlock, add_head, cap_length, clean_label, ellipse_path, excerpt,
    head_inset, layout_text, make_error, path_item, polygon_path, rect_path, rounded_rect_path,
    statements, text_item, text_on,
};
use crate::{
    Align, Dash, Error, ErrorCode, Item, ItemKind, Metrics, Paint, PathOp, PathOpKind, PointF,
    RectF, Role, Scene, SizeF, limits, parse_css_color, qt,
};
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

/// A participant.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct SeqParticipant {
    pub id: String,
    pub label: String,
    /// Drawn as a stick figure.
    pub actor: bool,
    /// The `box` it is in.
    pub box_index: i32,
    pub line: i32,
}

/// A `box` around participants.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct SeqBox {
    pub title: String,
    /// Validated, "" for the theme's.
    pub color: String,
    pub line: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum EventType {
    #[default]
    Message,
    Note,
    Activate,
    Deactivate,
    BlockStart,
    BlockSection,
    BlockEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum NotePlace {
    LeftOf,
    #[default]
    RightOf,
    Over,
}

/// One event of the diagram, top to bottom.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct SeqEvent {
    pub kind: EventType,
    /// Message: participants; Note: the first and last (Over A,B); Activate…: `from`.
    pub from: i32,
    pub to: i32,
    pub text: String,
    pub dotted: bool,
    pub start_head: Head,
    pub end_head: Head,
    /// `->>+`.
    pub activate_target: bool,
    /// `->>-`.
    pub deactivate_source: bool,
    /// autonumber (0: none).
    pub number: i32,
    pub place: NotePlace,
    /// `loop`, `alt`, … (BlockStart), `else`, `and`, `option` (BlockSection).
    pub keyword: String,
    /// `rect`'s colour (validated).
    pub color: String,
    pub line: i32,
}

/// A parsed sequence diagram.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct SequenceDiagram {
    pub participants: Vec<SeqParticipant>,
    pub boxes: Vec<SeqBox>,
    pub events: Vec<SeqEvent>,
    pub title: String,
}

/// `s` starts with the word `kw` (then its end, a space or a colon).
fn starts_with_word(s: &str, kw: &str, case_insensitive: bool) -> bool {
    let n = kw.len();
    let head_matches = if case_insensitive {
        s.get(..n).is_some_and(|h| h.eq_ignore_ascii_case(kw))
    } else {
        s.starts_with(kw)
    };
    head_matches
        && s[n..]
            .chars()
            .next()
            .is_none_or(|c| qt::is_space(c) || c == ':')
}

struct Parser {
    d: SequenceDiagram,
    ids: HashMap<String, i32>,
    /// Blocks and the box being read: keyword, line.
    open: Vec<(String, i32)>,
    box_index: i32,
    /// Inside `accDescr {` from this line.
    acc_descr_line: i32,
    line: i32,
    messages: usize,
    number: i32,
    step: i32,
}

type Step = Result<(), Error>;

impl Parser {
    fn run(mut self, source: &str) -> Result<SequenceDiagram, Error> {
        let mut title = String::new();
        let st = statements(source, false, Some(&mut title));
        self.d.title = title;
        let Some(first) = st.first() else {
            return Err(make_error(ErrorCode::Empty, 0, ""));
        };
        if !starts_with_word(&first.text, "sequenceDiagram", false) {
            return Err(make_error(ErrorCode::UnknownType, first.line, ""));
        }
        for s in &st[1..] {
            self.statement(s)?;
        }
        if let Some((_, line)) = self.open.last() {
            return Err(make_error(ErrorCode::UnclosedBlock, *line, ""));
        }
        if self.acc_descr_line > 0 {
            return Err(make_error(
                ErrorCode::UnclosedBlock,
                self.acc_descr_line,
                "",
            ));
        }
        Ok(self.d)
    }

    /// The participant `name` (made now when new).
    fn participant(&mut self, name: &str) -> Result<i32, Error> {
        let id = name.trim().to_owned();
        if let Some(&index) = self.ids.get(&id) {
            return Ok(index);
        }
        if self.d.participants.len() >= limits::MAX_PARTICIPANTS {
            return Err(make_error(ErrorCode::TooLarge, self.line, "participants"));
        }
        let index = self.d.participants.len() as i32;
        self.d.participants.push(SeqParticipant {
            label: cap_length(&id),
            id: id.clone(),
            actor: false,
            box_index: self.box_index,
            line: self.line,
        });
        self.ids.insert(id, index);
        Ok(index)
    }

    fn event(&mut self, mut e: SeqEvent) -> Step {
        if e.kind == EventType::Message || e.kind == EventType::Note {
            self.messages += 1;
            if self.messages > limits::MAX_MESSAGES {
                return Err(make_error(ErrorCode::TooLarge, self.line, "messages"));
            }
        }
        if self.d.events.len() >= limits::MAX_STATEMENTS {
            return Err(make_error(ErrorCode::TooLarge, self.line, "statements"));
        }
        e.line = self.line;
        self.d.events.push(e);
        Ok(())
    }

    fn statement(&mut self, st: &Statement) -> Step {
        static AS: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^(.*?[^\t\n\x0B\x0C\r ])[\t\n\x0B\x0C\r ]+as[\t\n\x0B\x0C\r ]+(.+)$")
                .expect("valid pattern")
        });
        self.line = st.line;
        let s = st.text.as_str();
        // `accDescr {` … `}` over several lines: not drawn.
        if self.acc_descr_line > 0 {
            if s.contains('}') {
                self.acc_descr_line = 0;
            }
            return Ok(());
        }
        if starts_with_word(s, "accDescr", false)
            && s[8..].trim().starts_with('{')
            && !s.contains('}')
        {
            self.acc_descr_line = self.line;
            return Ok(());
        }
        // participant A / actor A as Alice / create participant A
        let mut decl = s;
        if starts_with_word(decl, "create", false) {
            decl = decl[6..].trim();
        }
        let is_actor = starts_with_word(decl, "actor", false);
        if is_actor || starts_with_word(decl, "participant", false) {
            let mut rest = decl[if is_actor { 5 } else { 11 }..].trim();
            // Mermaid 11's `participant A@{ "type": "database" }`: the metadata is not drawn.
            if let Some(at) = rest.find("@{") {
                rest = rest[..at].trim();
            }
            let mut id = rest;
            let mut label = String::new();
            if let Some(m) = AS.captures(rest) {
                id = m.get(1).map_or("", |g| g.as_str());
                label = clean_label(&m[2]);
            }
            if id.is_empty() {
                return Err(make_error(ErrorCode::Syntax, self.line, excerpt(s)));
            }
            let p = self.participant(id)?;
            let sp = &mut self.d.participants[p as usize];
            if !label.is_empty() {
                sp.label = label;
            }
            sp.actor = is_actor;
            return Ok(());
        }
        if [
            "destroy",
            "links",
            "link",
            "properties",
            "details",
            "accDescr",
            "click",
        ]
        .iter()
        .any(|kw| starts_with_word(s, kw, false))
        {
            return Ok(());
        }
        if starts_with_word(s, "accTitle", false) {
            // `accTitle: …` (without the colon there is no title, not the keyword in it).
            if let Some(colon) = s.find(':').filter(|&c| c > 0)
                && self.d.title.is_empty()
            {
                self.d.title = clean_label(&s[colon + 1..]);
            }
            return Ok(());
        }
        if starts_with_word(s, "title", false) {
            let t = s[5..].trim();
            let t = t.strip_prefix(':').unwrap_or(t);
            self.d.title = clean_label(t);
            return Ok(());
        }
        if starts_with_word(s, "autonumber", false) {
            let args: Vec<&str> = s[10..]
                .trim()
                .split(' ')
                .filter(|a| !a.is_empty())
                .collect();
            if args.first() == Some(&"off") {
                self.number = 0;
                return Ok(());
            }
            // `autonumber [start [step]]`: 1 for each one missing or no positive number.
            self.number =
                qt::to_int_or_zero(args.first().copied().unwrap_or("")).clamp(1, 1_000_000);
            self.step = qt::to_int_or_zero(args.get(1).copied().unwrap_or("")).clamp(1, 1000);
            return Ok(());
        }
        if starts_with_word(s, "activate", false) || starts_with_word(s, "deactivate", false) {
            let on = s.starts_with("activate");
            let p = self.participant(&s[if on { 8 } else { 10 }..])?;
            return self.event(SeqEvent {
                kind: if on {
                    EventType::Activate
                } else {
                    EventType::Deactivate
                },
                from: p,
                to: -1,
                ..SeqEvent::default()
            });
        }
        if starts_with_word(s, "note", true) {
            return self.note(s[4..].trim());
        }
        if starts_with_word(s, "box", false) {
            if self.box_index >= 0 || !self.open.is_empty() {
                return Err(make_error(ErrorCode::Syntax, self.line, excerpt(s)));
            }
            let mut rest = s[3..].trim();
            let mut b = SeqBox {
                line: self.line,
                ..SeqBox::default()
            };
            // An optional colour first: a name, #hex, rgb(…) / rgba(…).
            let mut end: isize = rest.find(' ').map_or(-1, |e| e as isize);
            if rest.starts_with("rgb") {
                end = rest.find(')').map_or(-1, |e| e as isize) + 1;
            }
            let first = if end > 0 { &rest[..end as usize] } else { rest };
            let c = parse_css_color(first);
            if !c.is_empty() {
                b.color = c;
                rest = if end > 0 {
                    rest[end as usize..].trim()
                } else {
                    ""
                };
            }
            b.title = clean_label(rest);
            self.d.boxes.push(b);
            self.box_index = self.d.boxes.len() as i32 - 1;
            self.open.push(("box".to_owned(), self.line));
            return Ok(());
        }
        for kw in ["loop", "alt", "opt", "par", "critical", "break", "rect"] {
            if !starts_with_word(s, kw, false) {
                continue;
            }
            if self.open.len() >= limits::MAX_NESTING {
                return Err(make_error(ErrorCode::TooLarge, self.line, "nesting"));
            }
            let rest = s[kw.len()..].trim();
            let mut e = SeqEvent {
                kind: EventType::BlockStart,
                keyword: kw.to_owned(),
                from: -1,
                to: -1,
                ..SeqEvent::default()
            };
            if kw == "rect" {
                e.color = parse_css_color(rest);
            } else {
                e.text = clean_label(rest);
            }
            self.open.push((kw.to_owned(), self.line));
            return self.event(e);
        }
        for kw in ["else", "and", "option"] {
            if !starts_with_word(s, kw, false) {
                continue;
            }
            if self.open.last().is_none_or(|(k, _)| k == "box") {
                return Err(make_error(ErrorCode::Syntax, self.line, excerpt(s)));
            }
            return self.event(SeqEvent {
                kind: EventType::BlockSection,
                keyword: kw.to_owned(),
                text: clean_label(&s[kw.len()..]),
                from: -1,
                to: -1,
                ..SeqEvent::default()
            });
        }
        if s == "end" {
            let Some((kw, _)) = self.open.pop() else {
                return Err(make_error(ErrorCode::UnexpectedEnd, self.line, ""));
            };
            if kw == "box" {
                self.box_index = -1;
                return Ok(());
            }
            return self.event(SeqEvent {
                kind: EventType::BlockEnd,
                from: -1,
                to: -1,
                ..SeqEvent::default()
            });
        }
        self.message(s)
    }

    fn note(&mut self, rest: &str) -> Step {
        static RE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)^(left of|right of|over) (.+)$").expect("valid pattern")
        });
        // (The part before the colon with its spaces collapsed: no backtracking over long runs.)
        let Some(colon) = rest.find(':') else {
            return Err(make_error(ErrorCode::Syntax, self.line, excerpt(rest)));
        };
        let head = brulion_qt::simplified(&rest[..colon]);
        let Some(m) = RE.captures(&head) else {
            return Err(make_error(ErrorCode::Syntax, self.line, excerpt(rest)));
        };
        let place = brulion_util::unicode::to_lower(&m[1]);
        let place = match place.as_str() {
            "left of" => NotePlace::LeftOf,
            "right of" => NotePlace::RightOf,
            _ => NotePlace::Over,
        };
        let who: Vec<&str> = m.get(2).map_or("", |g| g.as_str()).split(',').collect();
        if who.len() > 2 || (who.len() == 2 && place != NotePlace::Over) {
            return Err(make_error(ErrorCode::Syntax, self.line, excerpt(rest)));
        }
        let from = self.participant(who[0])?;
        let to = if who.len() == 2 {
            self.participant(who[1])?
        } else {
            from
        };
        self.event(SeqEvent {
            kind: EventType::Note,
            place,
            from,
            to,
            text: clean_label(&rest[colon + 1..]),
            ..SeqEvent::default()
        })
    }

    fn message(&mut self, s: &str) -> Step {
        static RE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"^([^\-<>:,;+][^<>:,;]*?) ?(<<-->>|<<->>|-->>|->>|--x|-x|--\)|-\)|-->|->) ?([+-]?) ?([^\-<>:,;+][^<>:,;]*?)$",
            )
            .expect("valid pattern")
        });
        // The participants and the arrow before the first colon, spaces collapsed (no
        // backtracking over long runs of them); the text after it as written.
        let colon = s.find(':');
        let head = brulion_qt::simplified(colon.map_or(s, |c| &s[..c]));
        let Some(m) = RE.captures(&head) else {
            return Err(make_error(ErrorCode::Syntax, self.line, excerpt(s)));
        };
        let from = self.participant(&m[1])?;
        let to = self.participant(&m[4])?;
        let arrow = &m[2];
        let mut e = SeqEvent {
            kind: EventType::Message,
            from,
            to,
            dotted: arrow.contains("--"),
            ..SeqEvent::default()
        };
        if arrow.starts_with("<<") {
            e.start_head = Head::Arrow;
            e.end_head = Head::Arrow;
        } else if arrow.ends_with(">>") {
            e.end_head = Head::Arrow;
        } else if arrow.ends_with('x') {
            e.end_head = Head::Cross;
        } else if arrow.ends_with(')') {
            e.end_head = Head::Open;
        }
        e.activate_target = &m[3] == "+";
        e.deactivate_source = &m[3] == "-";
        e.text = colon.map_or_else(String::new, |c| clean_label(&s[c + 1..]));
        if self.number > 0 {
            e.number = self.number;
            self.number = (self.number + self.step).min(1_000_000_000);
        }
        self.event(e)
    }
}

pub(crate) fn parse_sequence(source: &str) -> Result<SequenceDiagram, Error> {
    Parser {
        d: SequenceDiagram::default(),
        ids: HashMap::new(),
        open: Vec::new(),
        box_index: -1,
        acc_descr_line: 0,
        line: 0,
        messages: 0,
        number: 0,
        step: 1,
    }
    .run(source)
}

fn translate(items: &mut [Item], d: PointF) {
    for it in items {
        it.rect.translate(d);
        for op in &mut it.path {
            op.p += d;
            op.c1 += d;
            op.c2 += d;
        }
    }
}

fn line_path(a: PointF, b: PointF) -> Vec<PathOp> {
    vec![PathOp::move_to(a), PathOp::line_to(b)]
}

/// `list.value(i)`: 0 outside it.
fn value(list: &[f64], i: i32) -> f64 {
    usize::try_from(i)
        .ok()
        .and_then(|i| list.get(i))
        .copied()
        .unwrap_or(0.0)
}

pub(crate) fn draw_sequence(d: &SequenceDiagram, m: &Metrics) -> Scene {
    let mut scene = Scene {
        title: d.title.clone(),
        ..Scene::default()
    };
    let fs = m.font_size;
    let p_count = d.participants.len() as i32;
    let text_max = fs * 16.0;

    // Participants: their boxes and the room the messages and notes between them need.
    let mut names = Vec::new();
    let mut box_w = Vec::new();
    let mut box_h: f64 = 0.0;
    for p in &d.participants {
        let name = layout_text(m, &p.label, fs, false, fs * 11.0);
        box_w.push((name.size.width + 2.0 * fs).max(fs * 6.5));
        box_h = box_h.max(name.size.height + fs * 1.3);
        names.push(name);
    }
    let figure_h = fs * 2.6; // an actor's stick figure above its name
    let any_actor = d.participants.iter().any(|p| p.actor);
    let head_h = if any_actor {
        box_h.max(figure_h + box_h - fs * 0.6)
    } else {
        box_h
    };
    let mut gap = vec![0.0; (p_count - 1).max(0) as usize];
    for i in 0..(p_count - 1).max(0) as usize {
        gap[i] = (box_w[i] + box_w[i + 1]) / 2.0 + fs * 2.0;
    }
    struct Need {
        a: i32,
        b: i32,
        width: f64,
    }
    let mut needs: Vec<Need> = Vec::new();
    let mut texts = vec![TextBlock::default(); d.events.len()];
    for (k, e) in d.events.iter().enumerate() {
        match e.kind {
            EventType::Message => {
                texts[k] = layout_text(m, &e.text, fs * 0.95, false, text_max);
                let w = texts[k].size.width + if e.number > 0 { fs * 1.6 } else { 0.0 };
                if e.from == e.to {
                    needs.push(Need {
                        a: e.from,
                        b: e.from + 1,
                        width: w + fs * 3.0,
                    });
                } else {
                    needs.push(Need {
                        a: e.from.min(e.to),
                        b: e.from.max(e.to),
                        width: w + fs * 2.0,
                    });
                }
            }
            EventType::Note => {
                texts[k] = layout_text(m, &e.text, fs * 0.92, false, text_max);
                let w = texts[k].size.width + fs * 1.4;
                match e.place {
                    NotePlace::RightOf => needs.push(Need {
                        a: e.from,
                        b: e.from + 1,
                        width: w + value(&box_w, e.from + 1) / 2.0 + fs,
                    }),
                    NotePlace::LeftOf => needs.push(Need {
                        a: e.from - 1,
                        b: e.from,
                        width: w + value(&box_w, e.from - 1) / 2.0 + fs,
                    }),
                    NotePlace::Over if e.from == e.to => {
                        needs.push(Need {
                            a: e.from - 1,
                            b: e.from,
                            width: w / 2.0 + value(&box_w, e.from - 1) / 2.0 + fs * 0.5,
                        });
                        needs.push(Need {
                            a: e.from,
                            b: e.from + 1,
                            width: w / 2.0 + value(&box_w, e.from + 1) / 2.0 + fs * 0.5,
                        });
                    }
                    NotePlace::Over => needs.push(Need {
                        a: e.from.min(e.to),
                        b: e.from.max(e.to),
                        width: w - fs * 3.0,
                    }),
                }
            }
            EventType::BlockStart | EventType::BlockSection => {
                let text = if e.text.is_empty() {
                    String::new()
                } else {
                    format!("[{}]", e.text)
                };
                texts[k] = layout_text(m, &text, fs * 0.9, false, text_max);
            }
            _ => {}
        }
    }
    needs.sort_by_key(|n| n.b - n.a); // (stable)
    for n in &needs {
        if n.a < 0 || n.b >= p_count || n.a >= n.b {
            continue;
        }
        let (a, b) = (n.a as usize, n.b as usize);
        let have: f64 = gap[a..b].iter().sum();
        if have < n.width {
            for g in &mut gap[a..b] {
                *g += (n.width - have) / f64::from(n.b - n.a);
            }
        }
    }
    let mut cx = vec![0.0; p_count as usize];
    for i in 0..p_count as usize {
        cx[i] = if i == 0 {
            box_w[0] / 2.0
        } else {
            cx[i - 1] + gap[i - 1]
        };
    }

    // Top: the title, room for box titles, the participants.
    let mut back: Vec<Item> = Vec::new();
    let mut middle: Vec<Item> = Vec::new();
    let mut front: Vec<Item> = Vec::new();
    let mut y = 0.0;
    let mut title = TextBlock::default();
    if !d.title.is_empty() {
        title = layout_text(m, &d.title, fs * 1.15, true, fs * 40.0);
        y += title.size.height + 10.0;
    }
    let mut box_titles = Vec::new();
    let mut box_title_h: f64 = 0.0;
    for b in &d.boxes {
        let t = layout_text(m, &b.title, fs * 0.95, true, fs * 20.0);
        if !b.title.is_empty() {
            box_title_h = box_title_h.max(t.size.height + 6.0);
        }
        box_titles.push(t);
    }
    let box_top = y;
    if !d.boxes.is_empty() {
        y += 8.0 + box_title_h;
    }
    let actors_top = y;
    y += head_h + fs;

    // The events, top to bottom.
    struct Open {
        start: usize,
        top: f64,
        min_p: i32,
        max_p: i32,
        /// y, event.
        sections: Vec<(f64, usize)>,
    }
    let mut open: Vec<Open> = Vec::new();
    let mut active: Vec<Vec<f64>> = vec![Vec::new(); p_count as usize]; // activation starts
    let touch = |open: &mut Vec<Open>, p: i32| {
        for o in open.iter_mut() {
            o.min_p = o.min_p.min(p);
            o.max_p = o.max_p.max(p);
        }
    };
    const ACT_W: f64 = 10.0;
    let activation_edge = |active: &Vec<Vec<f64>>, p: i32, right_side: bool| {
        let n = active[p as usize].len();
        if n == 0 {
            return cx[p as usize];
        }
        let center = cx[p as usize] + (n - 1) as f64 * ACT_W / 2.0;
        if right_side {
            center + ACT_W / 2.0
        } else {
            center - ACT_W / 2.0
        }
    };
    let close_activation = |active: &mut Vec<Vec<f64>>, middle: &mut Vec<Item>, p: i32, at: f64| {
        let Some(top) = active[p as usize].pop() else {
            return;
        };
        let center = cx[p as usize] + active[p as usize].len() as f64 * ACT_W / 2.0;
        middle.push(path_item(
            rect_path(&RectF::new(
                center - ACT_W / 2.0,
                top,
                ACT_W,
                (at - top).max(8.0),
            )),
            Paint::role(Role::ActivationFill),
            Paint::role(Role::ActivationStroke),
            1.0,
            Dash::Solid,
        ));
    };
    // A message's number (autonumber) in a circle around `at`.
    let add_number = |middle: &mut Vec<Item>, number: i32, at: PointF| {
        let n = layout_text(m, &number.to_string(), fs * 0.72, true, 0.0);
        let r = (n.size.width / 2.0 + 3.0).max(fs * 0.62);
        middle.push(path_item(
            ellipse_path(at, r, r),
            Paint::role(Role::NumberFill),
            Paint::default(),
            0.0,
            Dash::Solid,
        ));
        middle.push(text_item(
            &n,
            RectF::new(at.x - r, at.y - n.size.height / 2.0, 2.0 * r, n.size.height),
            Paint::role(Role::NumberText),
            Align::HCenter,
        ));
    };
    let mut rect_fills: Vec<Item> = Vec::new(); // `rect` blocks, under everything
    for (k, e) in d.events.iter().enumerate() {
        let t = &texts[k];
        match e.kind {
            EventType::Message => {
                touch(&mut open, e.from);
                touch(&mut open, e.to);
                let color = Paint::role(Role::Line);
                let dash = if e.dotted { Dash::Dashed } else { Dash::Solid };
                const WIDTH: f64 = 1.4;
                if e.from == e.to {
                    let x0 = activation_edge(&active, e.from, true);
                    let text_x = x0 + if e.number > 0 { fs * 1.6 } else { 6.0 };
                    if !e.text.is_empty() {
                        front.push(text_item(
                            t,
                            RectF::new(text_x, y, t.size.width, t.size.height),
                            Paint::role(Role::LineText),
                            Align::Left,
                        ));
                    }
                    y += t.size.height + 4.0;
                    let (loop_w, loop_h) = (fs * 2.4, fs * 1.6);
                    let tip = PointF::new(x0, y + loop_h);
                    let p = vec![
                        PathOp::move_to(PointF::new(x0, y)),
                        PathOp::line_to(PointF::new(x0 + loop_w, y)),
                        PathOp::line_to(PointF::new(x0 + loop_w, y + loop_h)),
                        PathOp::line_to(tip + PointF::new(head_inset(e.end_head, WIDTH), 0.0)),
                    ];
                    middle.push(path_item(p, Paint::default(), color.clone(), WIDTH, dash));
                    add_head(
                        &mut middle,
                        e.end_head,
                        tip,
                        PointF::new(-1.0, 0.0),
                        color,
                        WIDTH,
                    );
                    if e.number > 0 {
                        add_number(&mut middle, e.number, PointF::new(x0, y));
                    }
                    y += loop_h + fs * 0.9;
                } else {
                    let right = e.to > e.from;
                    let x0 = activation_edge(&active, e.from, right);
                    if e.activate_target {
                        active[e.to as usize].push(y + t.size.height + 4.0);
                    }
                    let x1 = activation_edge(&active, e.to, !right);
                    let mid = (x0 + x1) / 2.0;
                    if !e.text.is_empty() {
                        front.push(text_item(
                            t,
                            RectF::new(mid - t.size.width / 2.0, y, t.size.width, t.size.height),
                            Paint::role(Role::LineText),
                            Align::HCenter,
                        ));
                    }
                    y += t.size.height + 4.0;
                    let dir = if right { 1.0 } else { -1.0 };
                    let a = PointF::new(x0, y);
                    let b = PointF::new(x1, y);
                    let la = a + PointF::new(dir * head_inset(e.start_head, WIDTH), 0.0);
                    let lb = b - PointF::new(dir * head_inset(e.end_head, WIDTH), 0.0);
                    middle.push(path_item(
                        line_path(la, lb),
                        Paint::default(),
                        color.clone(),
                        WIDTH,
                        dash,
                    ));
                    add_head(
                        &mut middle,
                        e.end_head,
                        b,
                        PointF::new(dir, 0.0),
                        color.clone(),
                        WIDTH,
                    );
                    add_head(
                        &mut middle,
                        e.start_head,
                        a,
                        PointF::new(-dir, 0.0),
                        color,
                        WIDTH,
                    );
                    if e.number > 0 {
                        add_number(&mut middle, e.number, a);
                    }
                    y += fs * 1.1;
                }
                if e.deactivate_source {
                    close_activation(&mut active, &mut middle, e.from, y - fs * 1.1);
                }
            }
            EventType::Note => {
                touch(&mut open, e.from);
                touch(&mut open, e.to);
                let w = t.size.width + fs * 1.4;
                let h = t.size.height + fs * 0.9;
                let (left, nw) = match e.place {
                    NotePlace::RightOf => (activation_edge(&active, e.from, true) + fs * 0.6, w),
                    NotePlace::LeftOf => {
                        (activation_edge(&active, e.from, false) - fs * 0.6 - w, w)
                    }
                    NotePlace::Over => {
                        let (cf, ct) = (cx[e.from as usize], cx[e.to as usize]);
                        let pad = if e.from == e.to { 0.0 } else { fs * 1.5 };
                        let a = cf.min(ct) - pad;
                        let b = cf.max(ct) + pad;
                        let nw = w.max(b - a);
                        ((a + b) / 2.0 - nw / 2.0, nw)
                    }
                };
                let r = RectF::new(left, y + 4.0, nw, h);
                front.push(path_item(
                    rect_path(&r),
                    Paint::role(Role::NoteFill),
                    Paint::role(Role::NoteStroke),
                    1.0,
                    Dash::Solid,
                ));
                front.push(text_item(t, r, Paint::role(Role::NoteText), Align::HCenter));
                y += h + fs * 1.0;
            }
            EventType::Activate => active[e.from as usize].push(y - fs * 0.4),
            EventType::Deactivate => {
                close_activation(&mut active, &mut middle, e.from, y - fs * 0.4)
            }
            EventType::BlockStart => {
                open.push(Open {
                    start: k,
                    top: y,
                    min_p: i32::MAX,
                    max_p: -1,
                    sections: Vec::new(),
                });
                y += t.size.height.max(fs * 1.3) + fs * 0.9;
            }
            EventType::BlockSection => {
                if let Some(last) = open.last_mut() {
                    last.sections.push((y, k));
                    y += t.size.height.max(fs) + fs * 0.6;
                }
            }
            EventType::BlockEnd => {
                let Some(o) = open.pop() else {
                    continue;
                };
                let start = &d.events[o.start];
                let depth = open.len() as f64;
                let (a, b) = if o.max_p < 0 {
                    (0, p_count - 1)
                } else {
                    (o.min_p, o.max_p)
                };
                let left = if p_count > 0 {
                    let i = a.max(0) as usize;
                    cx[i] - box_w[i] / 2.0
                } else {
                    0.0
                } + depth * 5.0
                    - fs * 0.4;
                let right = if p_count > 0 {
                    let i = (p_count - 1).min(b) as usize;
                    cx[i] + box_w[i] / 2.0
                } else {
                    0.0
                } - depth * 5.0
                    + fs * 0.4;
                let r = RectF::new(left, o.top, (right - left).max(fs * 6.0), y - o.top + 2.0);
                if start.keyword == "rect" {
                    let fill = if start.color.is_empty() {
                        Paint::role(Role::FrameLabelFill)
                    } else {
                        Paint {
                            role: Role::None,
                            color: start.color.clone(),
                        }
                    };
                    rect_fills.push(path_item(
                        rect_path(&r),
                        fill,
                        Paint::default(),
                        0.0,
                        Dash::Solid,
                    ));
                    y += fs * 0.6;
                    continue;
                }
                front.push(path_item(
                    rect_path(&r),
                    Paint::default(),
                    Paint::role(Role::FrameStroke),
                    1.0,
                    Dash::Solid,
                ));
                // The keyword in a tab at the top left, the condition next to it.
                let kw = layout_text(m, &start.keyword, fs * 0.85, true, 0.0);
                let tab_w = kw.size.width + fs * 1.2;
                let tab_h = kw.size.height + 4.0;
                let tl = r.top_left();
                front.push(path_item(
                    polygon_path(&[
                        tl,
                        tl + PointF::new(tab_w, 0.0),
                        tl + PointF::new(tab_w, tab_h - 5.0),
                        tl + PointF::new(tab_w - 6.0, tab_h),
                        tl + PointF::new(0.0, tab_h),
                    ]),
                    Paint::role(Role::FrameLabelFill),
                    Paint::role(Role::FrameStroke),
                    1.0,
                    Dash::Solid,
                ));
                front.push(text_item(
                    &kw,
                    RectF::new(tl.x, tl.y + 2.0, tab_w - 2.0, kw.size.height),
                    Paint::role(Role::FrameText),
                    Align::HCenter,
                ));
                let cond = &texts[o.start];
                if !start.text.is_empty() {
                    front.push(text_item(
                        cond,
                        RectF::new(
                            tl.x + tab_w + fs * 0.5,
                            tl.y + 2.0,
                            cond.size.width,
                            cond.size.height,
                        ),
                        Paint::role(Role::FrameText),
                        Align::Left,
                    ));
                }
                for &(sy, ev) in &o.sections {
                    front.push(path_item(
                        line_path(PointF::new(r.left(), sy), PointF::new(r.right(), sy)),
                        Paint::default(),
                        Paint::role(Role::FrameStroke),
                        1.0,
                        Dash::Dashed,
                    ));
                    let st = &texts[ev];
                    if !d.events[ev].text.is_empty() {
                        front.push(text_item(
                            st,
                            RectF::new(r.left(), sy + 3.0, r.width, st.size.height),
                            Paint::role(Role::FrameText),
                            Align::HCenter,
                        ));
                    }
                }
                y += fs * 0.9;
            }
        }
    }
    y += fs * 0.4;
    for p in 0..p_count {
        while !active[p as usize].is_empty() {
            close_activation(&mut active, &mut middle, p, y);
        }
    }
    let bottom_top = y + fs * 0.4;
    let bottom = bottom_top + head_h;

    // Participants (top and bottom) and their lifelines.
    let draw_participant = |front: &mut Vec<Item>, i: usize, top: f64, at_top: bool| {
        let p = &d.participants[i];
        let n = &names[i];
        if !p.actor {
            let r = RectF::new(
                cx[i] - box_w[i] / 2.0,
                top + head_h - box_h,
                box_w[i],
                box_h,
            );
            front.push(path_item(
                rounded_rect_path(&r, 3.0),
                Paint::role(Role::ActorFill),
                Paint::role(Role::ActorStroke),
                1.2,
                Dash::Solid,
            ));
            front.push(text_item(
                n,
                r,
                Paint::role(Role::ActorText),
                Align::HCenter,
            ));
            return;
        }
        // A stick figure, its name under it (at the top) or over it (at the bottom).
        let name_h = n.size.height + 4.0;
        let fig_top = if at_top {
            top + head_h - name_h - figure_h
        } else {
            top + name_h
        };
        let hr = figure_h * 0.16;
        let head_c = PointF::new(cx[i], fig_top + hr);
        let neck = fig_top + 2.0 * hr;
        let hip = fig_top + figure_h * 0.68;
        let foot = fig_top + figure_h;
        let mut body = ellipse_path(head_c, hr, hr);
        let mut line = |a: PointF, b: PointF| {
            body.push(PathOp::move_to(a));
            body.push(PathOp::line_to(b));
        };
        line(PointF::new(cx[i], neck), PointF::new(cx[i], hip));
        line(
            PointF::new(cx[i] - figure_h * 0.3, neck + figure_h * 0.16),
            PointF::new(cx[i] + figure_h * 0.3, neck + figure_h * 0.16),
        );
        line(
            PointF::new(cx[i], hip),
            PointF::new(cx[i] - figure_h * 0.24, foot),
        );
        line(
            PointF::new(cx[i], hip),
            PointF::new(cx[i] + figure_h * 0.24, foot),
        );
        front.push(path_item(
            body,
            Paint::role(Role::ActorFill),
            Paint::role(Role::ActorStroke),
            1.4,
            Dash::Solid,
        ));
        let ny = if at_top {
            top + head_h - name_h + 2.0
        } else {
            top
        };
        front.push(text_item(
            n,
            RectF::new(cx[i] - box_w[i] / 2.0, ny, box_w[i], n.size.height),
            Paint::role(Role::ActorText),
            Align::HCenter,
        ));
    };
    for (i, &x) in cx.iter().enumerate().take(p_count as usize) {
        back.push(path_item(
            line_path(
                PointF::new(x, actors_top + head_h),
                PointF::new(x, bottom_top),
            ),
            Paint::default(),
            Paint::role(Role::Lifeline),
            1.0,
            Dash::Dashed,
        ));
        draw_participant(&mut front, i, actors_top, true);
        draw_participant(&mut front, i, bottom_top, false);
    }
    // Boxes around their participants, under everything.
    let mut boxes: Vec<Item> = Vec::new();
    for (b, bx) in d.boxes.iter().enumerate() {
        let mut left = f64::MAX;
        let mut right = f64::MIN;
        for i in 0..p_count as usize {
            if d.participants[i].box_index != b as i32 {
                continue;
            }
            left = left.min(cx[i] - box_w[i] / 2.0 - fs * 0.6);
            right = right.max(cx[i] + box_w[i] / 2.0 + fs * 0.6);
        }
        if left > right {
            continue;
        }
        let r = RectF::new(left, box_top, right - left, bottom + 8.0 - box_top);
        let fill = if bx.color.is_empty() {
            Paint::role(Role::ClusterFill)
        } else {
            Paint {
                role: Role::None,
                color: bx.color.clone(),
            }
        };
        boxes.push(path_item(
            rect_path(&r),
            fill,
            Paint::role(Role::ClusterStroke),
            1.0,
            Dash::Solid,
        ));
        if !bx.title.is_empty() {
            let color = if bx.color.is_empty() {
                Paint::role(Role::ClusterText)
            } else {
                Paint {
                    role: Role::None,
                    color: text_on(&bx.color, "#1f2430", "#f3f1ec"),
                }
            };
            boxes.push(text_item(
                &box_titles[b],
                RectF::new(r.left(), box_top + 4.0, r.width, box_titles[b].size.height),
                color,
                Align::HCenter,
            ));
        }
    }

    let mut items = boxes;
    items.extend(rect_fills);
    items.extend(back);
    items.extend(middle);
    items.extend(front);
    // Everything inside the scene, a margin around it.
    let mut min_x = f64::MAX;
    let mut max_x = f64::MIN;
    let mut max_y = bottom + if d.boxes.is_empty() { 0.0 } else { 8.0 };
    for it in &items {
        if it.kind == ItemKind::Text {
            min_x = min_x.min(it.rect.left());
            max_x = max_x.max(it.rect.right());
            max_y = max_y.max(it.rect.bottom());
        }
        for op in &it.path {
            if op.kind == PathOpKind::Close {
                continue;
            }
            min_x = min_x.min(op.p.x);
            max_x = max_x.max(op.p.x);
            max_y = max_y.max(op.p.y);
        }
    }
    if min_x > max_x {
        min_x = 0.0;
        max_x = 0.0;
    }
    const MARGIN: f64 = 8.0;
    let mut width = max_x - min_x + 2.0 * MARGIN;
    if !d.title.is_empty() {
        width = width.max(title.size.width + 2.0 * MARGIN);
    }
    translate(
        &mut items,
        PointF::new(
            MARGIN - min_x + (width - 2.0 * MARGIN - (max_x - min_x)) / 2.0,
            MARGIN,
        ),
    );
    if !d.title.is_empty() {
        items.insert(
            0,
            text_item(
                &title,
                RectF::new(0.0, MARGIN, width, title.size.height),
                Paint::role(Role::Title),
                Align::HCenter,
            ),
        );
    }
    scene.items = items;
    scene.size = SizeF::new(width, max_y + 2.0 * MARGIN);
    scene
}
