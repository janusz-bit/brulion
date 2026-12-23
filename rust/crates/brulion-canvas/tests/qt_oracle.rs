//! The differential test: every input of `qt_oracle.txt.gz` (written by `oracle/generate.py` from
//! what the C++ canvas module answered: generated canvases read, drawn, edited by seeded scripts,
//! merged and rewritten, their mutations, fragments, card lines, JSON numbers and strings, paths
//! and colours) gives the same answer here — compared by the SHA-256 of the answer, written in the
//! format `oracle/oracle.cpp` writes. Set BRULION_CANVAS_DUMP to a folder to have the answers that
//! differ written there (`NNNN.txt`, the row's number in the fixture).

use std::collections::HashSet;
use std::io::Read;

use brulion_canvas::json::{json_number, json_string};
use brulion_canvas::*;
use brulion_markdown::{LinkKind, ParsedNote, VaultConfig};
use brulion_qt::geom::{Point, Rect, Size};
use sha2::{Digest, Sha256};

const F: char = '\u{1f}';
const R: char = '\u{1e}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn n(v: i64) -> String {
    v.to_string()
}
fn idx(v: Option<usize>) -> String {
    v.map_or("-1".into(), |i| i.to_string())
}
fn d(v: f64) -> String {
    brulion_qt::number_g(v, 17)
}
fn b(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}
fn pt(p: Point) -> String {
    format!("{},{}", d(p.x), d(p.y))
}
fn rect(r: &Rect) -> String {
    format!("{},{},{},{}", d(r.x), d(r.y), d(r.w), d(r.h))
}
fn sorted(s: &HashSet<String>) -> String {
    let mut l: Vec<&String> = s.iter().collect();
    l.sort();
    l.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("|")
}
fn join(fields: &[&str], sep: char) -> String {
    fields.join(&sep.to_string())
}

fn describe(c: &Canvas) -> String {
    let mut out = format!(
        "layout{F}{}{F}{}{F}{}",
        b(c.layout.is_some()),
        c.nodes.len(),
        c.edges.len()
    );
    for x in &c.nodes {
        let s = node_style(x);
        out.push(R);
        out += &join(
            &[
                &x.id,
                &x.r#type,
                &d(x.x),
                &d(x.y),
                &d(x.width),
                &d(x.height),
                &x.color,
                &x.text,
                &x.file,
                &x.subpath,
                &x.url,
                &x.label,
                &x.background,
                &x.background_style,
                b(x.changed()),
                &s.shape,
                &s.border,
                &s.text_align,
            ],
            F,
        );
    }
    for e in &c.edges {
        out.push(R);
        out += &join(
            &[
                &e.id,
                &e.from_node,
                &e.to_node,
                &e.from_side,
                &e.to_side,
                &e.from_end,
                &e.to_end,
                &e.color,
                &e.label,
                b(e.changed()),
                b(e.arrow_at_start()),
                b(e.arrow_at_end()),
            ],
            F,
        );
    }
    out
}

fn shape_text(s: &EdgeShape) -> String {
    let mut arrows: Vec<String> = s.start_arrow.iter().map(|p| pt(*p)).collect();
    arrows.push("/".into());
    arrows.extend(s.end_arrow.iter().map(|p| pt(*p)));
    join(
        &[
            b(s.valid),
            &pt(s.start),
            &pt(s.c1),
            &pt(s.c2),
            &pt(s.end),
            &arrows.join(" "),
            &pt(s.label_point),
            side_name(s.from_side),
            side_name(s.to_side),
            &if s.valid { svg_path(s) } else { String::new() },
        ],
        F,
    )
}

fn geometry(c: &Canvas) -> String {
    let mut out = format!("bounds{F}{}", rect(&bounds(c)));
    for x in &c.nodes {
        out.push(F);
        out += &rect(&node_rect(x));
    }
    for e in &c.edges {
        let s = edge_shape(c, e);
        out.push(R);
        out += &shape_text(&s);
        if s.valid {
            out += &format!(
                "{F}{}{F}{}",
                d(distance_to(&s, Point::new(0.0, 0.0))),
                pt(bezier_point(&s, 0.25))
            );
        }
    }
    let bb = bounds(c).adjusted(-50.0, -50.0, 50.0, 50.0);
    out.push(R);
    out += "hits";
    for i in 0..=6 {
        for j in 0..=6 {
            let p = Point::new(
                bb.left() + bb.width() * f64::from(i) / 6.0,
                bb.top() + bb.height() * f64::from(j) / 6.0,
            );
            out += &format!(
                "{F}{}/{}/{}",
                idx(node_at(c, p, false, 12.0)),
                idx(node_at(c, p, true, 12.0)),
                idx(edge_at(c, p, 6.0))
            );
        }
    }
    let quarter = Rect::new(bb.x, bb.y, bb.width() / 2.0, bb.height() / 2.0);
    out.push(R);
    out += &format!(
        "{}{F}{}",
        sorted(&nodes_in(c, &quarter, false)),
        sorted(&nodes_in(c, &quarter, true))
    );
    let mut groups = HashSet::new();
    for x in c.nodes.iter().filter(|x| x.is_group()) {
        out += &format!("{F}{}:{}", x.id, sorted(&group_contents(c, &x.id)));
        groups.insert(x.id.clone());
    }
    out += &format!("{F}{}", sorted(&with_group_contents(c, &groups)));
    if let Some(first) = c.nodes.first() {
        let r = node_rect(first);
        for p in [
            bb.top_left(),
            bb.center(),
            r.center() + Point::new(1.0, 3.0),
        ] {
            out += &format!("{F}{}", side_name(nearest_side(&r, p)));
            out += &format!(
                "{F}{}",
                shape_text(&loose_shape(&r, nearest_side(&r, p), p))
            );
        }
    }
    out
}

fn kind_number(k: LinkKind) -> i64 {
    match k {
        LinkKind::Wiki => 0,
        LinkKind::Embed => 1,
        LinkKind::BlockRef => 2,
        LinkKind::BlockEmbed => 3,
        LinkKind::Markdown => 4,
        LinkKind::Url => 5,
    }
}

fn note_text(note: &ParsedNote) -> String {
    let mut out = format!(
        "{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}",
        note.title,
        note.tags.join("|"),
        note.blocks.len(),
        note.tasks.len(),
        note.reminders.len(),
        note.block_ids.len(),
        note.properties.len(),
        note.frontmatter.len(),
        note.aliases.len(),
        b(note.journal_date.is_some())
    );
    for l in &note.links {
        out.push(F);
        out += &join(
            &[
                &n(kind_number(l.kind)),
                &l.target,
                &l.heading,
                &l.block_id,
                &l.display,
                &n(l.line as i64),
            ],
            '|',
        );
    }
    for h in &note.headings {
        out += &format!("{F}{}|{}|{}", h.level, h.text, h.line);
    }
    for bl in &note.blocks {
        out += &format!(
            "{F}{}|{}|{}|{}|{}|{}|{}",
            bl.line,
            bl.end_line,
            bl.tags.join(","),
            b(bl.task.is_some()),
            bl.reminders.len(),
            bl.id,
            bl.properties.len()
        );
    }
    out
}

fn indexing(c: &Canvas) -> String {
    // The frozen C++ oracle predates indexing group `background` pictures (fixed in
    // `brulion-canvas/src/indextext.rs`): clear them only on the temporary clone passed to
    // `index_text` when comparing against the C++ SHA-256. Every other part of the row
    // (`describe`, `write_canvas`, `geometry`, `fragment_text`, and all non-background index
    // segments) still checks the untouched canvas verbatim, and `tests/index.rs` tests group
    // backgrounds directly.
    let mut legacy;
    let for_index = if c
        .nodes
        .iter()
        .any(|n| n.is_group() && !n.background.trim().is_empty())
    {
        legacy = c.clone();
        for n in &mut legacy.nodes {
            if n.is_group() {
                n.background.clear();
            }
        }
        &legacy
    } else {
        c
    };
    let t = index_text(for_index);
    let mut out = t.text.clone();
    for s in &t.segments {
        out += &format!(
            "{F}{}-{}:{}:{}",
            s.first_line, s.last_line, s.node_id, s.edge_id
        );
    }
    let lines = t.text.bytes().filter(|&c| c == b'\n').count() + 2;
    out.push(R);
    for i in 0..=lines {
        let (node, edge) = node_at_line(&t, i).unwrap_or_default();
        out += &format!("{node}/{edge} ");
    }
    out.push(R);
    out += &note_text(&index_note(
        "Plany/Tablica Ąę.canvas",
        &t.text,
        &VaultConfig::default(),
    ));
    out
}

fn fancy() -> SvgOptions {
    SvgOptions {
        dark: true,
        padding: 10.0,
        max_pixels: 500.0,
        font_family: "Inter & \"<x>\"".into(),
        picture_data_url: Some(Box::new(|path: &str| {
            if path.ends_with(".png") {
                "data:image/png;base64,iVBORw0KGgo=\n ".into()
            } else if path.ends_with(".jpg") {
                "javascript:alert(1)".into()
            } else {
                String::new()
            }
        })),
        note_text: Some(Box::new(|path: &str, sub: &str| {
            format!("# {path}\n- [ ] {sub}\n> cytat **ważny**\n```\nkod ąę\n```\n1) punkt")
        })),
    }
}

fn pictures(c: &Canvas) -> String {
    let plain = SvgOptions::default();
    let dark = fancy();
    let mut out = format!(
        "{}{R}{}{R}{}{F}{}{F}{}{F}{}",
        to_svg(c, &plain),
        to_svg(c, &dark),
        d(svg_size(c, &plain).width),
        d(svg_size(c, &plain).height),
        d(svg_size(c, &dark).width),
        d(svg_size(c, &dark).height)
    );
    for x in &c.nodes {
        for shape in [
            "diamond",
            "parallelogram",
            "document",
            "predefined-process",
            "database",
            "pill",
        ] {
            out.push(F);
            out += &outline_path(shape, Size::new(x.width, x.height));
        }
    }
    out
}

// ---- the edit scripts (the same in oracle.cpp) ---------------------------------------------------

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    fn pick<'a>(&mut self, l: &[&'a str]) -> &'a str {
        l[(self.next() % l.len() as u32) as usize]
    }
    fn node(&mut self, c: &Canvas) -> String {
        let v = self.next();
        if c.nodes.is_empty() {
            String::new()
        } else {
            c.nodes[(v % c.nodes.len() as u32) as usize].id.clone()
        }
    }
    fn edge(&mut self, c: &Canvas) -> String {
        let v = self.next();
        if c.edges.is_empty() {
            String::new()
        } else {
            c.edges[(v % c.edges.len() as u32) as usize].id.clone()
        }
    }
    fn coord(&mut self) -> f64 {
        f64::from((self.next() % 2001) as i32 - 1000) / 4.0
    }
    fn rect(&mut self) -> Rect {
        let x = self.coord();
        let y = self.coord();
        let w = f64::from((self.next() % 600) as i32 - 100) / 2.0;
        let h = f64::from((self.next() % 400) as i32 - 50) / 2.0;
        Rect::new(x, y, w, h)
    }
    fn nodes(&mut self, c: &Canvas) -> HashSet<String> {
        let count = 1 + self.next() % 3;
        (0..count).map(|_| self.node(c)).collect()
    }
}

const TEXTS: &[&str] = &[
    "Zażółć gęślą jaźń",
    "# Plan\n\n- [ ] zadanie 📅 2026-11-21\n- [[Dom]] i #remont",
    "",
    "```js\nlet a = 1",
    "---\ntags: [x]\n---\nkey:: value",
    "\"cudzysłów\" \\ \t\n\u{1} 😀 ŁÓDŹ",
    "Zobacz [[Projekty/Kuchnia.md#Szafki]] i ![[a.png]]\r\n\r\n",
    "<!-- komentarz",
    "$$\nx^2",
    "  ",
];
const FILES: &[&str] = &[
    "Projekty/Kuchnia.md",
    "assets/płytki.jpg",
    "a.png",
    "C#.md",
    "a/[Szkic] 1.png",
    "Inny.canvas",
    "",
    "dok.PDF",
];
const SUBPATHS: &[&str] = &["", "#Szafki", "Ogród", "#^abc", "#a|b"];
const URLS: &[&str] = &[
    "https://example.com/żółw",
    "nie adres",
    "mailto:a@b.pl",
    "https://a b",
    "",
    "http://[::1]/x",
];
const LONG_LABEL: &str = concat!(
    "😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀",
    "😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀",
    "😀😀😀😀😀😀😀"
);
const LABELS: &[&str] = &[
    "Etap 1",
    "",
    "  Długa   etykieta\tz  odstępami  ",
    "<b>&</b>",
    LONG_LABEL,
];
const SIDES: &[&str] = &["", "top", "right", "bottom", "left", "diagonal"];
const COLORS: &[&str] = &["1", "6", "7", "#ABC", "#ff8800", "", "red", " 3 "];
const STYLES: &[&str] = &["cover", "ratio", "bogus", ""];

fn one(id: String) -> HashSet<String> {
    HashSet::from([id])
}

fn edited(mut c: Canvas, seed: u64, steps: i64, log: &mut String) -> Canvas {
    let mut r = Rng(seed);
    let mut counter = 0;
    let mut ids = move || {
        counter += 1;
        format!("x{counter}")
    };
    for _ in 0..steps {
        let op = r.next() % 24;
        *log += &format!("{op} ");
        match op {
            0 => {
                let t = r.pick(TEXTS);
                let rr = r.rect();
                c = add_node(c, make_text_node(t, &rr, &mut ids));
            }
            1 => {
                let f = r.pick(FILES);
                let s = r.pick(SUBPATHS);
                let rr = r.rect();
                c = add_node(c, make_file_node(f, s, &rr, &mut ids));
            }
            2 => {
                let u = r.pick(URLS);
                let rr = r.rect();
                c = add_node(c, make_link_node(u, &rr, &mut ids));
            }
            3 => {
                let from = r.node(&c);
                let fs = r.pick(SIDES);
                let to = r.node(&c);
                let ts = r.pick(SIDES);
                let (next, id) = connect_nodes(c, &from, fs, &to, ts, &mut ids);
                c = next;
                *log += &format!("{} ", id.unwrap_or_default());
            }
            4 => {
                let nodes = r.nodes(&c);
                let e = r.edge(&c);
                let nodes = if r.next() % 2 == 1 {
                    nodes
                } else {
                    HashSet::new()
                };
                c = remove_items(c, &nodes, &one(e));
            }
            5 => {
                let nodes = r.nodes(&c);
                let dx = if r.next().is_multiple_of(3) {
                    0.0
                } else {
                    r.coord()
                };
                let dy = r.coord();
                c = move_nodes(c, &nodes, Point::new(dx, dy));
            }
            6 => {
                let id = r.node(&c);
                let rr = r.rect();
                c = set_node_rect(c, &id, &rr);
            }
            7 => {
                let id = r.node(&c);
                c = set_node_text(c, &id, r.pick(TEXTS));
            }
            8 => {
                let id = r.node(&c);
                let f = r.pick(FILES);
                let s = r.pick(SUBPATHS);
                c = set_node_file(c, &id, f, s);
            }
            9 => {
                let id = r.node(&c);
                c = set_node_url(c, &id, r.pick(URLS));
            }
            10 => {
                let id = r.node(&c);
                c = set_group_label(c, &id, r.pick(LABELS));
            }
            11 => {
                let id = r.node(&c);
                let f = r.pick(FILES);
                let s = r.pick(STYLES);
                c = set_group_background(c, &id, f, s);
            }
            12 => {
                let nodes = r.nodes(&c);
                let e = r.edge(&c);
                c = set_color(c, &nodes, &one(e), r.pick(COLORS));
            }
            13 => {
                let e = r.edge(&c);
                c = set_edge_label(c, &e, r.pick(LABELS));
            }
            14 => {
                let e = r.edge(&c);
                let start = r.next() % 2 == 1;
                let end = r.next() % 2 == 1;
                c = set_edge_ends(c, &one(e), start, end);
            }
            15 => {
                let e = r.edge(&c);
                let fs = r.pick(SIDES);
                let ts = r.pick(SIDES);
                c = set_edge_sides(c, &e, fs, ts);
            }
            16 => {
                let e = r.edge(&c);
                c = reverse_edges(c, &one(e));
            }
            17 => {
                let nodes = r.nodes(&c);
                let dx = r.coord();
                let dy = r.coord();
                let (next, copies) = duplicate(c, &nodes, Point::new(dx, dy), &mut ids);
                c = next;
                *log += &format!("{} ", copies.join(","));
            }
            18 => {
                let nodes = r.nodes(&c);
                let label = r.pick(LABELS);
                let (next, id) = group(c, &nodes, label, &mut ids);
                c = next;
                *log += &format!("{} ", id.unwrap_or_default());
            }
            19 => {
                let nodes = r.nodes(&c);
                c = ungroup(c, &nodes);
            }
            20 => {
                let nodes = r.nodes(&c);
                let how = [
                    Align::Left,
                    Align::HCenter,
                    Align::Right,
                    Align::Top,
                    Align::VCenter,
                    Align::Bottom,
                ][(r.next() % 6) as usize];
                c = align(c, &nodes, how);
            }
            21 => {
                let mut nodes = r.nodes(&c);
                nodes.extend(r.nodes(&c));
                let horizontal = r.next() % 2 == 1;
                c = distribute(c, &nodes, horizontal);
            }
            22 => {
                let nodes = r.nodes(&c);
                let order = [Order::Front, Order::Back, Order::Forward, Order::Backward]
                    [(r.next() % 4) as usize];
                c = reorder(c, &nodes, order);
            }
            _ => {
                let nodes = r.nodes(&c);
                let x = r.coord();
                let y = r.coord();
                if let Some(fragment) = parse_fragment(&fragment_text(&c, &nodes, &HashSet::new()))
                {
                    let (next, pasted) = paste(c, &fragment, Point::new(x, y), &mut ids);
                    c = next;
                    *log += &format!("{} ", pasted.join(","));
                }
            }
        }
    }
    c
}

fn error(e: ReadError) -> String {
    format!(
        "E{}",
        match e {
            ReadError::NotJson => 1,
            ReadError::NotCanvas => 2,
            ReadError::TooLarge => 3,
        }
    )
}

fn answer(mode: &str, input: &str) -> String {
    let f: Vec<&str> = input.split(F).collect();
    let at = |i: usize| f.get(i).copied().unwrap_or_default();
    let int = |i: usize| at(i).parse::<i64>().unwrap_or(0);
    match mode {
        "read" => match read_canvas(input) {
            Err(e) => error(e),
            Ok(c) => {
                let first = c.nodes.first().map(|x| x.id.clone()).unwrap_or_default();
                format!(
                    "{}{R}{}{R}{}{R}{}{R}{}",
                    describe(&c),
                    write_canvas(&c),
                    geometry(&c),
                    indexing(&c),
                    fragment_text(&c, &one(first), &HashSet::new())
                )
            }
        },
        "svg" => match read_canvas(input) {
            Err(e) => error(e),
            Ok(c) => pictures(&c),
        },
        "edit" => match read_canvas(at(0)) {
            Err(e) => error(e),
            Ok(c) => {
                let mut log = String::new();
                let c = edited(c, at(1).parse().unwrap_or(0), int(2), &mut log);
                let text = write_canvas(&c);
                let back = read_canvas(&text).map_or("E".into(), |b| describe(&b));
                format!(
                    "{log}{R}{}{R}{text}{R}{back}{R}{}{R}{}",
                    describe(&c),
                    geometry(&c),
                    indexing(&c)
                )
            }
        },
        "merge" => match read_canvas(at(0)) {
            Err(e) => error(e),
            Ok(base) => {
                let mut log = String::new();
                let ours = edited(base.clone(), at(1).parse().unwrap_or(0), int(3), &mut log);
                let theirs = edited(base.clone(), at(2).parse().unwrap_or(0), int(3), &mut log);
                let m = merge(Some(&base), &ours, &theirs);
                let u = merge(None, &ours, &theirs);
                let mc = merge_counts(&ours, &theirs, &m);
                let files = merge_canvas_files(
                    &write_canvas(&base),
                    &write_canvas(&ours),
                    &write_canvas(&theirs),
                );
                format!(
                    "{log}{R}{}{R}{}{R}{}{R}{}{R}{}{R}{}",
                    describe(&m),
                    write_canvas(&m),
                    describe(&u),
                    write_canvas(&u),
                    [
                        mc.ours,
                        mc.theirs,
                        mc.common,
                        mc.only_ours,
                        mc.only_theirs,
                        mc.changed,
                        mc.merged
                    ]
                    .map(|v| v.to_string())
                    .join(&F.to_string()),
                    files.unwrap_or_else(|| "-".into())
                )
            }
        },
        "files" => merge_canvas_files(at(0), at(1), at(2)).unwrap_or_else(|| "-".into()),
        "rewrite" => match rewrite_canvas(
            input,
            &mut |t| t.replace("[[Dom", "[[Archiwum/Dom"),
            &mut |p| {
                if let Some(rest) = p.strip_prefix("Projekty/") {
                    format!("Archiwum/{rest}")
                } else if p == "a.png" {
                    String::new()
                } else if p == "b.png" {
                    "obrazy/b.png".into()
                } else {
                    p.into()
                }
            },
        ) {
            Some((out, paths)) => format!("{out}{F}{paths}"),
            None => "-".into(),
        },
        "fragment" => match parse_fragment(input) {
            Some(c) => format!("{}{R}{}", describe(&c), write_canvas(&c)),
            None => "-".into(),
        },
        "lines" => plain_lines(at(0), int(1) as i32, int(2) as i32)
            .iter()
            .map(|(l, level)| format!("{l}{F}{level}{R}"))
            .collect(),
        "number" => json_number(f64::from_bits(
            u64::from_str_radix(at(0), 16).expect("hex bits"),
        )),
        "string" => json_string(input),
        "misc" => {
            let fs = default_size(FILE_TYPE, at(0));
            join(
                &[
                    b(is_canvas_path(at(0))),
                    &canvas_title(at(0)),
                    &file_link(at(0), at(1)),
                    &d(fs.width),
                    &d(fs.height),
                    &color_hex(at(2), false),
                    &color_hex(at(2), true),
                    &normalize_color(at(2)),
                    &n(i64::from(preset_index(at(2)))),
                    b(side_from(at(2)).is_some()),
                ],
                F,
            )
        }
        _ => "?".into(),
    }
}

// The C++'s answers hash full-precision doubles (edges' arrowheads, distances) that come from
// the platform's libm (hypot): dumped on Linux x86_64, they differ in the last digit on aarch64
// (glibc's) and Windows (MSVC's) — 387 and 393 of 7986 rows on CI, 2026-12-05 — as the C++'s own
// would there.
#[cfg_attr(
    not(all(target_os = "linux", target_arch = "x86_64")),
    ignore = "dumped with Linux x86_64's libm (full-precision doubles)"
)]
#[test]
fn answers_as_the_cpp_module() {
    let mut text = String::new();
    flate2::read::GzDecoder::new(&include_bytes!("qt_oracle.txt.gz")[..])
        .read_to_string(&mut text)
        .expect("gzip");
    let dump = std::env::var("BRULION_CANVAS_DUMP").ok();
    let mut total = 0;
    let mut failed: Vec<String> = Vec::new();
    for (row, line) in text.lines().enumerate() {
        let mut fields = line.split('\t');
        let (Some(mode), Some(input), Some(expected)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        total += 1;
        let input = String::from_utf8(unhex(input)).expect("UTF-8 input");
        let got = answer(mode, &input);
        if sha256_hex(got.as_bytes()) != expected {
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).expect("dump folder");
                std::fs::write(format!("{dir}/{row:04}.txt"), &got).expect("dump");
            }
            failed.push(format!("{row} {mode}"));
        }
    }
    assert!(total > 7000, "the fixture has {total} rows");
    assert!(
        failed.is_empty(),
        "{} of {total} differ: {:?}",
        failed.len(),
        &failed[..failed.len().min(40)]
    );
}
