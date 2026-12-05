//! A canvas as an SVG picture (`svg.h`): the canvas view's "Export as SVG / PNG" and the HTML
//! exports' picture of a canvas. Cards as rounded rectangles in their colours, text cards' Markdown
//! as plain lines (headings bold, inline marks taken off, wrapped, cut at the card's bottom), file
//! cards with their name (a picture's data URL and a note's start when the caller gives them), link
//! cards with their address, groups as frames with their labels, edges as curves with arrowheads
//! and labels. Everything from the canvas is escaped; colours are only the presets or validated
//! hex; pictures only data: URLs of picture formats — nothing refers outside the file.
//!
//! Lines are wrapped and labels cut in UTF-16 units, as the C++ counts them; a cut through a
//! surrogate pair drops both halves, as Qt 6.12's `toUtf8()` drops a lone surrogate.

use std::fmt;
use std::sync::LazyLock;

use brulion_markdown::strip_inline_markup;
use brulion_qt::geom::{Point, Rect, Size};
use regex::Regex;

use crate::canvas::{Canvas, Edge, Node, node_style};
use crate::geometry::{
    GROUP_LABEL_HEIGHT, bounds, color_hex, edge_shape, max, min, node_rect, svg_path,
};

const CARD_RADIUS: f64 = 10.0;
const TEXT_SIZE: f64 = 15.0;
const TEXT_LINE: f64 = 22.0;
const CARD_PADDING: f64 = 14.0;

/// A picture file's data URL for its path.
pub type PictureDataUrl = Box<dyn Fn(&str) -> String>;
/// The Markdown a note card shows for its path and subpath.
pub type NoteText = Box<dyn Fn(&str, &str) -> String>;

/// How a canvas is drawn.
pub struct SvgOptions {
    pub dark: bool,
    /// Room around the cards.
    pub padding: f64,
    /// The picture's largest width or height in pixels (a huge canvas is scaled down to it).
    pub max_pixels: f64,
    pub font_family: String,
    /// A picture file's data URL ("data:image/png;base64,…"; "" for none): shown in its card.
    pub picture_data_url: Option<PictureDataUrl>,
    /// The Markdown a note card shows (its page, or its section for a subpath; "" for none).
    pub note_text: Option<NoteText>,
}

impl Default for SvgOptions {
    fn default() -> Self {
        SvgOptions {
            dark: false,
            padding: 40.0,
            max_pixels: 8192.0,
            font_family: "sans-serif".into(),
            picture_data_url: None,
            note_text: None,
        }
    }
}

impl fmt::Debug for SvgOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SvgOptions")
            .field("dark", &self.dark)
            .field("padding", &self.padding)
            .field("max_pixels", &self.max_pixels)
            .field("font_family", &self.font_family)
            .field("picture_data_url", &self.picture_data_url.is_some())
            .field("note_text", &self.note_text.is_some())
            .finish()
    }
}

fn num(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let r = (v * 100.0).round() / 100.0;
    let mut s = brulion_qt::number_f(r, 2);
    while s.contains('.') && (s.ends_with('0') || s.ends_with('.')) {
        s.pop();
    }
    if s == "-0" { "0".into() } else { s }
}

/// `QString::toHtmlEscaped()` and the characters XML 1.0 does not allow taken out.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            c if ((c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r'))
                || c == '\u{FFFE}'
                || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

/// Only data: URLs of picture formats, base64 (nothing from a file refers outside the picture).
fn safe_data_url(url: &str) -> bool {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^data:image/(png|jpeg|gif|webp|bmp|avif|svg\+xml);base64,[A-Za-z0-9+/=\s]*$")
            .expect("a valid pattern")
    });
    brulion_util::strings::utf16_len(url) < 64 * 1024 * 1024 && RE.is_match(url)
}

struct Palette {
    paper: &'static str,
    card: &'static str,
    border: &'static str,
    text: &'static str,
    muted: &'static str,
    edge: &'static str,
}

fn palette_for(dark: bool) -> Palette {
    if dark {
        Palette {
            paper: "#1e1e1e",
            card: "#262626",
            border: "#4a4a4a",
            text: "#dadada",
            muted: "#9a9a9a",
            edge: "#8a8a8a",
        }
    } else {
        Palette {
            paper: "#fafafa",
            card: "#ffffff",
            border: "#cfcfcf",
            text: "#222222",
            muted: "#6b6b6b",
            edge: "#8a8a8a",
        }
    }
}

/// UTF-16 units as text, a lone surrogate left out (what Qt 6.12's `QString::toUtf8()` writes of
/// one: its error handler's '?' is overwritten by the next character).
fn from_utf16_dropping(units: &[u16]) -> String {
    char::decode_utf16(units.iter().copied())
        .filter_map(Result::ok)
        .collect()
}

fn is_space_unit(u: u16) -> bool {
    char::from_u32(u32::from(u)).is_some_and(char::is_whitespace)
}

/// `QString::trimmed().isEmpty()` of UTF-16 units.
fn blank_units(s: &[u16]) -> bool {
    s.iter().all(|&u| is_space_unit(u))
}

/// Wrap one line at `width` UTF-16 units (by words; a long word is cut).
fn wrap(line: &str, width: i32) -> Vec<Vec<u16>> {
    let width = width.max(4) as usize;
    let units: Vec<u16> = line.encode_utf16().collect();
    let mut out: Vec<Vec<u16>> = Vec::new();
    // The indentation stays on the first line (a nested list item).
    let indent = units.iter().take_while(|&&u| u == u16::from(b' ')).count();
    let mut current: Vec<u16> = units[..indent].to_vec();
    for word in units[indent..].split(|&u| u == u16::from(b' ')) {
        if word.is_empty() {
            continue;
        }
        let mut word = word;
        while word.len() > width {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            out.push(word[..width].to_vec());
            word = &word[width..];
        }
        if blank_units(&current) {
            current.extend_from_slice(word);
        } else if current.len() + 1 + word.len() <= width {
            current.push(u16::from(b' '));
            current.extend_from_slice(word);
        } else {
            out.push(std::mem::replace(&mut current, word.to_vec()));
        }
    }
    if !current.is_empty() || out.is_empty() {
        out.push(current);
    }
    out
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The lines a card shows of Markdown text (inline marks taken off, list markers as "•"), wrapped
/// at `chars_per_line`, at most `max_lines`; with each line its heading's level (0: none).
pub fn plain_lines(markdown: &str, chars_per_line: i32, max_lines: i32) -> Vec<(String, i32)> {
    static HEADING: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s{0,3}(#{1,6})\s+(.*)$").expect("a valid pattern"));
    static BULLET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(\s*)([-*+]|\d+[.)])\s+(\[.\]\s+)?(.*)$").expect("a valid pattern")
    });
    let max_lines = usize::try_from(max_lines).unwrap_or(0);
    // Lines as UTF-16 until the end: a line holding only half of a cut surrogate pair is no blank
    // line to the C++ (its `toUtf8()` drops the half afterwards).
    let mut out: Vec<(Vec<u16>, i32)> = Vec::new();
    let text = markdown.replace("\r\n", "\n");
    let mut fenced = false;
    for raw in text.split('\n') {
        if out.len() >= max_lines {
            break;
        }
        let trimmed = raw.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        let mut level = 0;
        let line = if fenced {
            raw.to_owned()
        } else if let Some(m) = HEADING.captures(raw) {
            level = m[1].len() as i32;
            strip_inline_markup(&m[2])
        } else if let Some(b) = BULLET.captures(raw) {
            let check = b.get(3).map_or("", |m| m.as_str()).trim();
            let mark = if check.is_empty() {
                "•"
            } else if check == "[ ]" {
                "[ ]"
            } else {
                "[x]"
            };
            let indent = b[1].encode_utf16().count() / 2;
            format!(
                "{}{} {}",
                " ".repeat(indent),
                mark,
                strip_inline_markup(&b[4])
            )
        } else if let Some(rest) = trimmed.strip_prefix('>') {
            format!("│ {}", strip_inline_markup(rest.trim()))
        } else {
            strip_inline_markup(raw)
        };
        let width = if level > 0 {
            (chars_per_line * 3 / 4).max(4)
        } else {
            chars_per_line
        };
        for w in wrap(&line, width) {
            if out.len() >= max_lines {
                break;
            }
            out.push((w, level));
        }
    }
    while out.last().is_some_and(|(l, _)| blank_units(l)) {
        out.pop();
    }
    out.into_iter()
        .map(|(l, level)| (from_utf16_dropping(&l), level))
        .collect()
}

fn polygon_of(points: &[Point], attrs: &str) -> String {
    let mut pts = String::new();
    for p in points {
        pts.push_str(&format!("{},{} ", num(p.x), num(p.y)));
    }
    format!("<polygon points=\"{}\" {attrs}/>\n", pts.trim())
}

fn ellipse_of(centre: Point, rx: f64, ry: f64, attrs: &str) -> String {
    format!(
        "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" {attrs}/>\n",
        num(centre.x),
        num(centre.y),
        num(rx),
        num(ry)
    )
}

/// A document's outline: its bottom a wave.
fn document_of(r: &Rect, attrs: &str) -> String {
    let wave = min(r.height() / 6.0, 16.0);
    let low = num(r.bottom() - wave);
    format!(
        "<path d=\"M{} {} H{} V{low} Q{} {} {} {low} T{} {low} Z\" {attrs}/>\n",
        num(r.x),
        num(r.y),
        num(r.right()),
        num(r.right() - r.width() / 4.0),
        num(r.bottom() - 2.0 * wave),
        num(r.center().x),
        num(r.x)
    )
}

/// A rectangle's outline (a pill: round ends, a database: square, else the card's corners) with a
/// predefined process's two inner lines or a database's lid.
fn box_of(r: &Rect, shape: &str, attrs: &str) -> String {
    let radius = match shape {
        "pill" => r.height() / 2.0,
        "database" => 0.0,
        _ => CARD_RADIUS,
    };
    let mut out = format!(
        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" {attrs}/>\n",
        num(r.x),
        num(r.y),
        num(r.width()),
        num(r.height()),
        num(radius)
    );
    if shape == "predefined-process" {
        let inset = min(r.width() / 10.0, 20.0);
        for at in [r.left() + inset, r.right() - inset] {
            out.push_str(&format!(
                "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" {attrs}/>\n",
                num(at),
                num(r.y),
                num(at),
                num(r.bottom())
            ));
        }
    } else if shape == "database" {
        out.push_str(&ellipse_of(
            Point::new(r.center().x, r.y),
            r.width() / 2.0,
            min(r.height() / 6.0, 12.0),
            attrs,
        ));
    }
    out
}

/// The outline of a card of `shape` (node_style()) in `r` as SVG, `attrs` its fill and stroke.
fn shape_of(r: &Rect, shape: &str, attrs: &str) -> String {
    match shape {
        "circle" => ellipse_of(r.center(), r.width() / 2.0, r.height() / 2.0, attrs),
        "diamond" => polygon_of(
            &[
                Point::new(r.center().x, r.top()),
                Point::new(r.right(), r.center().y),
                Point::new(r.center().x, r.bottom()),
                Point::new(r.left(), r.center().y),
            ],
            attrs,
        ),
        "parallelogram" => {
            let skew = min(r.width() / 4.0, r.height() / 2.0);
            polygon_of(
                &[
                    Point::new(r.left() + skew, r.top()),
                    Point::new(r.right(), r.top()),
                    Point::new(r.right() - skew, r.bottom()),
                    Point::new(r.left(), r.bottom()),
                ],
                attrs,
            )
        }
        "document" => document_of(r, attrs),
        _ => box_of(r, shape, attrs),
    }
}

/// The stroke of a card's outline: its colour, 2 px, dashed or dotted; none when invisible.
fn stroke_of(color: &str, border: &str) -> String {
    if border == "invisible" {
        return "fill=\"none\" stroke=\"none\"".into();
    }
    let mut out = format!("fill=\"none\" stroke=\"{color}\" stroke-width=\"2\"");
    if border == "dashed" {
        out.push_str(" stroke-dasharray=\"8 6\"");
    } else if border == "dotted" {
        out.push_str(" stroke-dasharray=\"2 4\"");
    }
    out
}

/// `inner` (a card's lines, drawn from its left padding) aligned as `align` says in `r`.
fn aligned(inner: String, align: &str, r: &Rect) -> String {
    if align.is_empty() {
        return inner;
    }
    let centre = align == "center";
    let dx = if centre {
        r.width() / 2.0 - CARD_PADDING
    } else {
        r.width() - 2.0 * CARD_PADDING
    };
    format!(
        "<g text-anchor=\"{}\" transform=\"translate({} 0)\">\n{inner}</g>\n",
        if centre { "middle" } else { "end" },
        num(dx)
    )
}

fn path_of_points(points: &[Point]) -> String {
    let mut d = String::new();
    for p in points {
        d.push_str(if d.is_empty() { "M" } else { " L" });
        d.push_str(&format!("{} {}", num(p.x), num(p.y)));
    }
    d + " Z"
}

/// The outline of a card of `shape` ([`node_style`]: diamond, parallelogram, document,
/// predefined-process — with its two inner lines —, database — with its lid) as an SVG path in the
/// card's own units (0,0 its top-left, `size` its size): what the board draws for it. "" for a
/// rectangle, a pill or a circle (the board's rounded rectangle draws those).
pub fn outline_path(shape: &str, size: Size) -> String {
    let r = Rect::new(0.0, 0.0, size.width, size.height);
    let bx = format!("M0 0 H{} V{} H0 Z", num(r.width()), num(r.height()));
    match shape {
        "diamond" => path_of_points(&[
            Point::new(r.center().x, 0.0),
            Point::new(r.right(), r.center().y),
            Point::new(r.center().x, r.bottom()),
            Point::new(0.0, r.center().y),
        ]),
        "parallelogram" => {
            let skew = min(r.width() / 4.0, r.height() / 2.0);
            path_of_points(&[
                Point::new(skew, 0.0),
                Point::new(r.right(), 0.0),
                Point::new(r.right() - skew, r.bottom()),
                Point::new(0.0, r.bottom()),
            ])
        }
        "document" => {
            let d = document_of(&r, "");
            d.split('"').nth(1).unwrap_or_default().to_owned()
        }
        "predefined-process" => {
            let inset = min(r.width() / 10.0, 20.0);
            format!(
                "{bx} M{} 0 V{} M{} 0 V{}",
                num(inset),
                num(r.height()),
                num(r.width() - inset),
                num(r.height())
            )
        }
        "database" => {
            let rx = num(r.width() / 2.0);
            let ry = num(min(r.height() / 6.0, 12.0));
            format!(
                "{bx} M0 0 A{rx} {ry} 0 1 0 {} 0 A{rx} {ry} 0 1 0 0 0",
                num(r.width())
            )
        }
        _ => String::new(),
    }
}

/// The picture's rectangle in canvas units (the cards' bounds with the padding and room for group
/// labels).
fn picture_rect(c: &Canvas, options: &SvgOptions) -> Rect {
    let mut b = bounds(c);
    if b.is_null() {
        b = Rect::new(0.0, 0.0, 200.0, 120.0);
    }
    // Group labels above their frames.
    b.adjust(
        -options.padding,
        -options.padding - GROUP_LABEL_HEIGHT,
        options.padding,
        options.padding,
    );
    b
}

/// The picture's size in pixels [`to_svg`] writes (its width and height attributes).
pub fn svg_size(c: &Canvas, options: &SvgOptions) -> Size {
    let b = picture_rect(c, options);
    let scale = min(1.0, options.max_pixels / max(b.width(), b.height()));
    Size::new(
        max(1.0, (b.width() * scale).round()),
        max(1.0, (b.height() * scale).round()),
    )
}

/// The picture of a canvas as it is written: the palette, the options, the SVG so far.
struct Writer<'a> {
    p: Palette,
    options: &'a SvgOptions,
    out: String,
}

/// The first `n` UTF-16 units of `s` (a cut surrogate pair dropped) and their count.
fn left_utf16(s: &str, n: usize) -> (String, usize) {
    let units: Vec<u16> = s.encode_utf16().take(n).collect();
    (from_utf16_dropping(&units), units.len())
}

impl Writer<'_> {
    fn text(x: f64, y: f64, t: &str, size_px: f64, color: &str, bold: bool) -> String {
        format!(
            "<text x=\"{}\" y=\"{}\" font-size=\"{}\" fill=\"{color}\"{} xml:space=\"preserve\">{}</text>\n",
            num(x),
            num(y),
            num(size_px),
            if bold { " font-weight=\"600\"" } else { "" },
            esc(t)
        )
    }

    /// The size of a line of heading `level` (0: body text).
    fn line_size(level: i32) -> f64 {
        const SCALE: [f64; 4] = [1.0, 1.5, 1.3, 1.1];
        TEXT_SIZE * SCALE[level.clamp(0, 3) as usize]
    }

    /// A card's Markdown as lines from `top` down, clipped to the card.
    fn lines_in(&self, r: &Rect, top: f64, markdown: &str, clip: &str) -> String {
        let width = r.width() - 2.0 * CARD_PADDING;
        let chars = ((width / (TEXT_SIZE * 0.55)) as i32).max(4);
        let max_lines = (((r.bottom() - top - CARD_PADDING / 2.0) / TEXT_LINE) as i32)
            .saturating_add(1)
            .max(1);
        let lines = plain_lines(markdown, chars, max_lines.min(400));
        let mut s = format!("<g clip-path=\"url(#{clip})\">\n");
        let mut y = top;
        for (line, level) in &lines {
            let sz = Writer::line_size(*level);
            y += if *level > 0 { sz * 1.4 } else { TEXT_LINE };
            s.push_str(&Writer::text(
                r.x + CARD_PADDING,
                y - 6.0,
                line,
                sz,
                self.p.text,
                *level > 0,
            ));
        }
        s + "</g>\n"
    }

    fn group(&mut self, n: &Node) {
        let r = node_rect(n);
        let color = color_hex(&n.color, self.options.dark);
        let stroke = if color.is_empty() {
            self.p.border
        } else {
            &color
        };
        self.out.push_str(&format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"{}\" fill-opacity=\"{}\" stroke=\"{stroke}\" stroke-width=\"2\"/>\n",
            num(r.x),
            num(r.y),
            num(r.width()),
            num(r.height()),
            num(CARD_RADIUS),
            if color.is_empty() { self.p.card } else { &color },
            if color.is_empty() { "0.35" } else { "0.08" },
        ));
        if !n.label.is_empty() {
            self.out.push_str(&Writer::text(
                r.x + 4.0,
                r.y - 10.0,
                &brulion_qt::simplified(&n.label),
                TEXT_SIZE * 1.15,
                if color.is_empty() {
                    self.p.muted
                } else {
                    &color
                },
                true,
            ));
        }
    }

    fn edge(&mut self, c: &Canvas, e: &Edge) {
        let s = edge_shape(c, e);
        if !s.valid {
            return;
        }
        let own = color_hex(&e.color, self.options.dark);
        let color = if own.is_empty() { self.p.edge } else { &own };
        self.out.push_str(&format!(
            "<path d=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"3\" stroke-linecap=\"round\"/>\n",
            svg_path(&s)
        ));
        for arrow in [&s.start_arrow, &s.end_arrow] {
            if arrow.len() == 3 {
                self.out
                    .push_str(&polygon_of(arrow, &format!("fill=\"{color}\"")));
            }
        }
        if !e.label.trim().is_empty() {
            let (label, units) = left_utf16(&brulion_qt::simplified(&e.label), 200);
            self.edge_label(s.label_point, &label, units);
        }
    }

    fn edge_label(&mut self, at: Point, label: &str, units: usize) {
        let w = units as f64 * TEXT_SIZE * 0.55 + 16.0;
        self.out.push_str(&format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"28\" rx=\"6\" fill=\"{}\"/>\n",
            num(at.x - w / 2.0),
            num(at.y - 14.0),
            num(w),
            self.p.paper
        ));
        self.out.push_str(&format!(
            "<text x=\"{}\" y=\"{}\" font-size=\"{}\" fill=\"{}\" text-anchor=\"middle\" xml:space=\"preserve\">{}</text>\n",
            num(at.x),
            num(at.y + 5.0),
            num(TEXT_SIZE),
            self.p.text,
            esc(label)
        ));
    }

    /// A one-line muted title at a card's top (a file's name, a link's address).
    fn title_line(&self, r: &Rect, clip: &str, title: &str, bold: bool) -> String {
        format!(
            "<g clip-path=\"url(#{clip})\">{}</g>\n",
            Writer::text(
                r.x + CARD_PADDING,
                r.y + CARD_PADDING + TEXT_SIZE,
                title,
                TEXT_SIZE,
                self.p.muted,
                bold
            )
        )
    }

    /// A file card's content: its picture, else its name and the note's text.
    fn file_content(&self, n: &Node, r: &Rect, clip: &str) -> String {
        let data = self
            .options
            .picture_data_url
            .as_ref()
            .map(|f| f(&n.file))
            .unwrap_or_default();
        if !data.is_empty() && safe_data_url(&data) {
            return format!(
                "<image x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"xMidYMid meet\" clip-path=\"url(#{clip})\" href=\"{}\"/>\n",
                num(r.x),
                num(r.y),
                num(r.width()),
                num(r.height()),
                esc(&data)
            );
        }
        let mut s = self.title_line(
            r,
            clip,
            &format!("{}{}", file_name(&n.file), n.subpath),
            true,
        );
        let note = self
            .options
            .note_text
            .as_ref()
            .map(|f| f(&n.file, &n.subpath))
            .unwrap_or_default();
        if !note.is_empty() {
            s.push_str(&self.lines_in(r, r.y + CARD_PADDING + TEXT_LINE, &note, clip));
        }
        s
    }

    fn card(&mut self, n: &Node, index: usize) {
        let r = node_rect(n);
        let clip = format!("c{index}");
        let color = color_hex(&n.color, self.options.dark);
        let style = node_style(n);
        self.out.push_str(&shape_of(
            &r,
            &style.shape,
            &format!("fill=\"{}\" stroke=\"none\"", self.p.card),
        ));
        if !color.is_empty() {
            self.out.push_str(&shape_of(
                &r,
                &style.shape,
                &format!("fill=\"{color}\" fill-opacity=\"0.1\" stroke=\"none\""),
            ));
        }
        let content = if n.is_file() {
            self.file_content(n, &r, &clip)
        } else if n.is_link() {
            self.title_line(&r, &clip, n.url.trim(), false)
        } else {
            aligned(
                self.lines_in(&r, r.y + CARD_PADDING - 4.0, &n.text, &clip),
                &style.text_align,
                &r,
            )
        };
        self.out.push_str(&content);
        self.out.push_str(&shape_of(
            &r,
            &style.shape,
            &stroke_of(
                if color.is_empty() {
                    self.p.border
                } else {
                    &color
                },
                &style.border,
            ),
        ));
    }
}

/// The SVG file (UTF-8 text). An empty canvas is a small empty picture.
pub fn to_svg(c: &Canvas, options: &SvgOptions) -> String {
    let mut w = Writer {
        p: palette_for(options.dark),
        options,
        out: String::new(),
    };
    let b = picture_rect(c, options);
    let size = svg_size(c, options);
    let font = esc(if options.font_family.is_empty() {
        "sans-serif"
    } else {
        &options.font_family
    });
    w.out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\" font-family=\"{font}\">\n",
        num(size.width),
        num(size.height),
        num(b.x),
        num(b.y),
        num(b.width()),
        num(b.height())
    ));
    w.out.push_str(&format!(
        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>\n",
        num(b.x),
        num(b.y),
        num(b.width()),
        num(b.height()),
        w.p.paper
    ));
    w.out.push_str("<defs>\n");
    for (i, n) in c.nodes.iter().enumerate() {
        let r = node_rect(n);
        w.out.push_str(&format!(
            "<clipPath id=\"c{i}\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\"/></clipPath>\n",
            num(r.x),
            num(r.y),
            num(r.width()),
            num(r.height()),
            num(CARD_RADIUS)
        ));
    }
    w.out.push_str("</defs>\n");
    // Groups first (below everything), then edges, then the other cards in their order.
    for n in c.nodes.iter().filter(|n| n.is_group()) {
        w.group(n);
    }
    for e in &c.edges {
        w.edge(c, e);
    }
    for (i, n) in c.nodes.iter().enumerate() {
        if !n.is_group() {
            w.card(n, i);
        }
    }
    w.out + "</svg>\n"
}
