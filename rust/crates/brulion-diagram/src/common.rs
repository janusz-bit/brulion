//! The module's shared parts (the C++ `common_p.h` and `diagram.cpp`): statements of a source,
//! labels (quotes, entities, `<br>`, wrapping), styles, paths, arrowheads, colour arithmetic, the
//! approximate metrics, the type of a source and [`render`].

use crate::qt;
use crate::{
    Align, Dash, DiagramResult, Error, ErrorCode, Item, ItemKind, Kind, Metrics, Paint, PathOp,
    PointF, RectF, Scene, SizeF, limits,
};
use regex::Regex;
use std::f64::consts::PI;
use std::sync::LazyLock;

/// A statement of a source: its text (trimmed) and 1-based line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Statement {
    pub text: String,
    pub line: i32,
}

/// Is `line` (trimmed) a `%%` comment or a `%%{…}%%` directive?
fn is_comment(line: &str) -> bool {
    line.starts_with("%%")
}

/// `QChar::isLetterOrNumber()` of a UTF-16 unit.
fn unit_letter_or_number(u: u16) -> bool {
    char::from_u32(u32::from(u)).is_some_and(qt::is_letter_or_number)
}

/// Splits `line` at `;` outside quotes and brackets.
fn split_at_semicolons(line: &str) -> Vec<String> {
    let units: Vec<u16> = line.encode_utf16().collect();
    let mut out = Vec::new();
    let mut depth = 0;
    let mut quoted = false;
    let mut from = 0usize;
    let mut i = 0usize;
    while i < units.len() {
        let c = units[i];
        if c == u16::from(b'"') {
            quoted = !quoted;
        } else if quoted {
        } else if c == u16::from(b'[') || c == u16::from(b'(') || c == u16::from(b'{') {
            depth += 1;
        } else if (c == u16::from(b']') || c == u16::from(b')') || c == u16::from(b'}'))
            && depth > 0
        {
            depth -= 1;
        } else if c == u16::from(b';') && depth == 0 {
            // `#quot;`-style entities end in ';' too.
            let mut j = i as isize - 1;
            while j >= from as isize && unit_letter_or_number(units[j as usize]) {
                j -= 1;
            }
            if j >= from as isize && units[j as usize] == u16::from(b'#') && j < i as isize - 1 {
                i += 1;
                continue;
            }
            out.push(String::from_utf16_lossy(&units[from..i]));
            from = i + 1;
        }
        i += 1;
    }
    out.push(String::from_utf16_lossy(&units[from..]));
    out
}

/// The statements of `source`: front matter (`---` … `---` at the top: its `title:` in
/// `title`), `%%` comments and `%%{…}%%` directives skipped; `split_semicolons`: `a; b` are two
/// statements (outside quotes and brackets). Empty lines dropped.
pub(crate) fn statements(
    source: &str,
    split_semicolons: bool,
    mut title: Option<&mut String>,
) -> Vec<Statement> {
    let mut out = Vec::new();
    let lines: Vec<&str> = source.split('\n').collect();
    let mut i = 0;
    // Front matter: `---` on the first non-empty line, up to the next `---`.
    while i < lines.len() && lines[i].trim().is_empty() {
        i += 1;
    }
    if i < lines.len() && lines[i].trim() == "---" {
        let mut j = i + 1;
        while j < lines.len() && lines[j].trim() != "---" {
            j += 1;
        }
        if j < lines.len() {
            for line in &lines[i + 1..j] {
                let l = line.trim();
                if let Some(t) = title.as_deref_mut()
                    && l.starts_with("title:")
                    && !line.starts_with(' ')
                {
                    *t = clean_label(l["title:".len()..].trim());
                }
            }
            i = j + 1;
        }
    }
    let mut in_directive = false;
    while i < lines.len() {
        let l = lines[i].trim();
        let line = (i + 1) as i32;
        i += 1;
        // A directive over several lines: `%%{init: {` … `}}%%`.
        if in_directive {
            if l.ends_with("}%%") {
                in_directive = false;
            }
            continue;
        }
        if l.starts_with("%%{") && !l.ends_with("}%%") {
            in_directive = true;
            continue;
        }
        if l.is_empty() || is_comment(l) {
            continue;
        }
        if !split_semicolons {
            out.push(Statement {
                text: l.to_owned(),
                line,
            });
            continue;
        }
        for part in split_at_semicolons(l) {
            let part = part.trim();
            if !part.is_empty() {
                out.push(Statement {
                    text: part.to_owned(),
                    line,
                });
            }
        }
    }
    out
}

/// `#quot;`, `#35;`, `#x23;` and a few named entities (Mermaid's entity codes), and the HTML ones.
fn decode_entities(s: &str) -> String {
    const NAMED: [(&str, &str); 22] = [
        ("quot", "\""),
        ("amp", "&"),
        ("lt", "<"),
        ("gt", ">"),
        ("apos", "'"),
        ("nbsp", "\u{a0}"),
        ("hash", "#"),
        ("num", "#"),
        ("semi", ";"),
        ("colon", ":"),
        ("lpar", "("),
        ("rpar", ")"),
        ("lsqb", "["),
        ("rsqb", "]"),
        ("lbrace", "{"),
        ("rbrace", "}"),
        ("vert", "|"),
        ("hellip", "…"),
        ("ndash", "–"),
        ("mdash", "—"),
        ("copy", "©"),
        ("deg", "°"),
    ];
    let s: Vec<u16> = s.encode_utf16().collect();
    let mut out: Vec<u16> = Vec::with_capacity(s.len());
    let is = |u: u16, c: u8| u == u16::from(c);
    let digit = |u: u16| char::from_u32(u32::from(u)).is_some_and(qt::is_digit);
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if (is(c, b'#') || is(c, b'&')) && i + 2 < s.len() {
            let mut j = i + 1;
            if is(c, b'&') && is(s[j], b'#') {
                j += 1;
            }
            let hex_after = |k: usize| {
                k + 1 < s.len() && s[k + 1] < 128 && (s[k + 1] as u8).is_ascii_hexdigit()
            };
            let numeric = digit(s[j]) || ((is(s[j], b'x') || is(s[j], b'X')) && hex_after(j));
            let decimal = digit(s[j]);
            if numeric && !decimal {
                j += 1;
            }
            let start = j;
            while j < s.len() && j - start < 10 && unit_letter_or_number(s[j]) {
                j += 1;
            }
            if j < s.len() && is(s[j], b';') && j > start {
                let name = String::from_utf16_lossy(&s[start..j]);
                if numeric {
                    // (QString::toUInt: ASCII digits of the base only, base 16 after an optional
                    // "0x".)
                    let digits = if decimal {
                        name.as_str()
                    } else {
                        name.strip_prefix("0x")
                            .or_else(|| name.strip_prefix("0X"))
                            .filter(|d| !d.is_empty())
                            .unwrap_or(&name)
                    };
                    let valid = digits.bytes().all(|b| {
                        if decimal {
                            b.is_ascii_digit()
                        } else {
                            b.is_ascii_hexdigit()
                        }
                    });
                    let code = if valid && !digits.is_empty() {
                        u32::from_str_radix(digits, if decimal { 10 } else { 16 }).ok()
                    } else {
                        None
                    };
                    // Characters XML forbids (controls, surrogates) stay out.
                    if let Some(code) = code
                        && (0x20..=0x10ffff).contains(&code)
                        && !(0xd800..=0xdfff).contains(&code)
                        && code != 0xfffe
                        && code != 0xffff
                        && let Some(ch) = char::from_u32(code)
                    {
                        let mut buffer = [0u16; 2];
                        out.extend_from_slice(ch.encode_utf16(&mut buffer));
                        i = j + 1;
                        continue;
                    }
                } else if let Some(&(_, value)) = NAMED
                    .iter()
                    .find(|(n, _)| *n == brulion_util::unicode::to_lower(&name))
                {
                    out.extend(value.encode_utf16());
                    i = j + 1;
                    continue;
                }
            }
        }
        out.push(c);
        i += 1;
    }
    String::from_utf16_lossy(&out)
}

/// ASCII white space (PCRE2's `\s` without Unicode properties).
fn ascii_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}

/// ASCII word characters (PCRE2's `\w` without Unicode properties).
fn ascii_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// A markdown string's marks removed: `\*\*|__|(?<![\w*])\*(?!\s)|(?<!\s)\*(?![\w*])`, the
/// lookarounds matched by hand against the text as written.
fn remove_marks(t: &str) -> String {
    let chars: Vec<char> = t.chars().collect();
    let mut out = String::with_capacity(t.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if (c == '*' && next == Some('*')) || (c == '_' && next == Some('_')) {
            i += 2;
            continue;
        }
        if c == '*' {
            let prev = i.checked_sub(1).map(|p| chars[p]);
            let first =
                !prev.is_some_and(|p| ascii_word(p) || p == '*') && !next.is_some_and(ascii_space);
            let second =
                !prev.is_some_and(ascii_space) && !next.is_some_and(|n| ascii_word(n) || n == '*');
            if first || second {
                i += 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// A label as written (`"quoted"`, `` "`markdown`" ``, `#quot;` entities, `<br>`, simple
/// formatting tags) → its text, lines separated by '\n'.
pub(crate) fn clean_label(raw: &str) -> String {
    static BR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)<br[\t\n\x0B\x0C\r ]*/?>").expect("valid pattern"));
    static TAGS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)</?(?:b|i|u|s|em|strong|small|big|sub|sup|code|span|p|div)(?-u:\b)[^<>]*>")
            .expect("valid pattern")
    });
    let mut s = raw.trim();
    let mut markdown_string = false;
    if brulion_util::strings::utf16_len(s) >= 2 && s.starts_with('"') && s.ends_with('"') {
        s = &s[1..s.len() - 1];
        if brulion_util::strings::utf16_len(s) >= 2 && s.starts_with('`') && s.ends_with('`') {
            s = &s[1..s.len() - 1];
            markdown_string = true;
        }
    }
    // <br>, <br/>, <br /> — line breaks; \n in a markdown string too.
    let mut t = BR.replace_all(s, "\n").into_owned();
    if markdown_string {
        t = t.replace("\\n", "\n");
        t = remove_marks(&t);
    }
    // Simple formatting tags are shown as their text (Brulion draws no HTML).
    let t = TAGS.replace_all(&t, "").into_owned();
    let t = decode_entities(&t);
    // Lines trimmed, tabs as spaces.
    let t = t.replace('\t', " ").replace('\r', "");
    let lines: Vec<&str> = t.split('\n').map(str::trim).collect();
    cap_length(&lines.join("\n"))
}

/// Text cut to limits::MAX_LABEL_LENGTH UTF-16 units ("…" at the end when cut).
pub(crate) fn cap_length(text: &str) -> String {
    if brulion_util::strings::utf16_len(text) <= limits::MAX_LABEL_LENGTH {
        text.to_owned()
    } else {
        qt::cut_to(text, limits::MAX_LABEL_LENGTH - 1)
    }
}

/// Text laid out in lines.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct TextBlock {
    pub lines: Vec<String>,
    pub size: SizeF,
    pub line_height: f64,
    pub pixel_size: f64,
    pub bold: bool,
}

pub(crate) fn line_height_of(m: &Metrics, pixel_size: f64) -> f64 {
    let s = (m.measure)("Ag", pixel_size, false);
    s.height.max(pixel_size)
}

/// `text` ('\n': line breaks) wrapped at `max_width` (0: no wrapping), at most
/// limits::MAX_LABEL_LINES lines (the last ending in "…" when cut).
pub(crate) fn layout_text(
    m: &Metrics,
    text: &str,
    pixel_size: f64,
    bold: bool,
    max_width: f64,
) -> TextBlock {
    let mut out = TextBlock {
        pixel_size,
        bold,
        line_height: line_height_of(m, pixel_size),
        ..TextBlock::default()
    };
    let measure = |s: &str| (m.measure)(s, pixel_size, bold).width;
    let space = measure(" ");
    let mut width: f64 = 0.0;
    let mut cut = false;
    let max_lines = limits::MAX_LABEL_LINES;
    for para in text.split('\n') {
        if out.lines.len() >= max_lines {
            cut = true;
            break;
        }
        if max_width <= 0.0 {
            out.lines.push(para.to_owned());
            width = width.max(measure(para));
            continue;
        }
        let mut line = String::new();
        let mut line_w = 0.0;
        let words: Vec<&str> = para.split(' ').filter(|w| !w.is_empty()).collect();
        if words.is_empty() {
            out.lines.push(String::new());
        }
        for word in words {
            if out.lines.len() >= max_lines {
                cut = true;
                break;
            }
            let w = measure(word);
            if !line.is_empty() && line_w + space + w <= max_width {
                line.push(' ');
                line.push_str(word);
                line_w += space + w;
                continue;
            }
            if !line.is_empty() {
                out.lines.push(std::mem::take(&mut line));
                width = width.max(line_w);
                line_w = 0.0;
            }
            if w <= max_width {
                line = word.to_owned();
                line_w = w;
                continue;
            }
            // A word wider than a line: broken between characters (the last piece stays in `line`).
            let mut buffer = [0u8; 4];
            for ch in word.chars() {
                let ch = &*ch.encode_utf8(&mut buffer);
                let cw = measure(ch);
                if !line.is_empty() && line_w + cw > max_width {
                    if out.lines.len() >= max_lines {
                        cut = true;
                        break;
                    }
                    out.lines.push(std::mem::take(&mut line));
                    width = width.max(line_w);
                    line_w = 0.0;
                }
                line.push_str(ch);
                line_w += cw;
            }
        }
        if !line.is_empty() && out.lines.len() < max_lines {
            out.lines.push(line);
            width = width.max(line_w);
        } else if !line.is_empty() {
            cut = true;
        }
    }
    if cut && let Some(last) = out.lines.last_mut() {
        last.push('…');
        width = width.max(measure(last));
    }
    if out.lines.is_empty() {
        out.lines.push(String::new());
    }
    out.size = SizeF::new(width, out.line_height * out.lines.len() as f64);
    out
}

/// A text item for `t` centred (or aligned) in `rect`.
pub(crate) fn text_item(t: &TextBlock, rect: RectF, color: Paint, align: Align) -> Item {
    Item {
        kind: ItemKind::Text,
        rect,
        lines: t.lines.clone(),
        align,
        font_size: t.pixel_size,
        line_height: t.line_height,
        bold: t.bold,
        color,
        ..Item::default()
    }
}

pub(crate) fn rect_path(r: &RectF) -> Vec<PathOp> {
    polygon_path(&[
        r.top_left(),
        r.top_right(),
        r.bottom_right(),
        r.bottom_left(),
    ])
}

pub(crate) fn polygon_path(points: &[PointF]) -> Vec<PathOp> {
    let mut p = Vec::with_capacity(points.len() + 1);
    for (i, &point) in points.iter().enumerate() {
        p.push(if i == 0 {
            PathOp::move_to(point)
        } else {
            PathOp::line_to(point)
        });
    }
    if !points.is_empty() {
        p.push(PathOp::close());
    }
    p
}

/// An elliptic arc from angle `a0` to `a1` (radians, y down, any span ≤ 2π) as cubics, appended
/// (no Move: the caller's current point is the arc's start).
pub(crate) fn append_arc(path: &mut Vec<PathOp>, c: PointF, rx: f64, ry: f64, a0: f64, a1: f64) {
    let span = a1 - a0;
    let n = 1.max((span.abs() / (PI / 2.0) - 1e-9).ceil() as i32);
    let step = span / f64::from(n);
    // The control distance of a cubic for an arc of `step`.
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    for i in 0..n {
        let t0 = a0 + f64::from(i) * step;
        let t1 = t0 + step;
        let p0 = PointF::new(c.x + rx * t0.cos(), c.y + ry * t0.sin());
        let p1 = PointF::new(c.x + rx * t1.cos(), c.y + ry * t1.sin());
        let c1 = p0 + PointF::new(-rx * t0.sin() * k, ry * t0.cos() * k);
        let c2 = p1 - PointF::new(-rx * t1.sin() * k, ry * t1.cos() * k);
        path.push(PathOp::cubic_to(c1, c2, p1));
    }
}

pub(crate) fn ellipse_path(c: PointF, rx: f64, ry: f64) -> Vec<PathOp> {
    let mut p = vec![PathOp::move_to(PointF::new(c.x + rx, c.y))];
    append_arc(&mut p, c, rx, ry, 0.0, 2.0 * PI);
    p.push(PathOp::close());
    p
}

pub(crate) fn rounded_rect_path(r: &RectF, radius: f64) -> Vec<PathOp> {
    let rr = radius.min(r.width / 2.0).min(r.height / 2.0);
    if rr <= 0.01 {
        return rect_path(r);
    }
    let mut p = vec![
        PathOp::move_to(PointF::new(r.left() + rr, r.top())),
        PathOp::line_to(PointF::new(r.right() - rr, r.top())),
    ];
    append_arc(
        &mut p,
        PointF::new(r.right() - rr, r.top() + rr),
        rr,
        rr,
        -PI / 2.0,
        0.0,
    );
    p.push(PathOp::line_to(PointF::new(r.right(), r.bottom() - rr)));
    append_arc(
        &mut p,
        PointF::new(r.right() - rr, r.bottom() - rr),
        rr,
        rr,
        0.0,
        PI / 2.0,
    );
    p.push(PathOp::line_to(PointF::new(r.left() + rr, r.bottom())));
    append_arc(
        &mut p,
        PointF::new(r.left() + rr, r.bottom() - rr),
        rr,
        rr,
        PI / 2.0,
        PI,
    );
    p.push(PathOp::line_to(PointF::new(r.left(), r.top() + rr)));
    append_arc(
        &mut p,
        PointF::new(r.left() + rr, r.top() + rr),
        rr,
        rr,
        PI,
        3.0 * PI / 2.0,
    );
    p.push(PathOp::close());
    p
}

pub(crate) fn path_item(
    path: Vec<PathOp>,
    fill: Paint,
    stroke: Paint,
    width: f64,
    dash: Dash,
) -> Item {
    Item {
        kind: ItemKind::Path,
        path,
        fill,
        stroke,
        stroke_width: width,
        dash,
        ..Item::default()
    }
}

/// Line ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Head {
    #[default]
    None,
    Arrow,
    Open,
    Circle,
    Cross,
}

fn head_size(line_width: f64) -> f64 {
    7.0 + 1.6 * (line_width - 1.0).max(0.0)
}

/// How far before the tip of head `h` its line stops (under the head's base).
pub(crate) fn head_inset(h: Head, line_width: f64) -> f64 {
    match h {
        Head::Arrow => head_size(line_width) * 1.3 - 0.5, // the line runs under the head's base
        Head::Circle => head_size(line_width) / 2.0,
        Head::Open | Head::Cross | Head::None => 0.0,
    }
}

/// The unit vector from `a` to `b` (`fallback` when they are the same point).
pub(crate) fn unit_vector(a: PointF, b: PointF, fallback: PointF) -> PointF {
    let d = b - a;
    let len = d.x.hypot(d.y);
    if len > 1e-9 { d / len } else { fallback }
}

/// Draws head `h` at `tip` for a line arriving in direction `dir` (a unit vector).
pub(crate) fn add_head(
    items: &mut Vec<Item>,
    h: Head,
    tip: PointF,
    dir: PointF,
    color: Paint,
    line_width: f64,
) {
    let d = unit_vector(PointF::default(), dir, PointF::new(0.0, 1.0));
    let n = PointF::new(-d.y, d.x);
    let s = head_size(line_width);
    let base = tip - d * s * 1.3;
    let wing = n * s * 0.5; // an arrow's base and half its width
    match h {
        Head::Arrow => items.push(path_item(
            polygon_path(&[tip, base + wing, base - wing]),
            color,
            Paint::default(),
            0.0,
            Dash::Solid,
        )),
        Head::Open => items.push(path_item(
            vec![
                PathOp::move_to(base + wing),
                PathOp::line_to(tip),
                PathOp::line_to(base - wing),
            ],
            Paint::default(),
            color,
            line_width.max(1.0),
            Dash::Solid,
        )),
        Head::Circle => {
            let r = s / 2.0;
            items.push(path_item(
                ellipse_path(tip - d * r, r, r),
                color,
                Paint::default(),
                0.0,
                Dash::Solid,
            ));
        }
        Head::Cross => {
            let r = s * 0.55;
            let c = tip - d * r;
            let a = (d + n) * r * CROSS_ARM;
            let b = (d - n) * r * CROSS_ARM;
            items.push(path_item(
                vec![
                    PathOp::move_to(c - a),
                    PathOp::line_to(c + a),
                    PathOp::move_to(c - b),
                    PathOp::line_to(c + b),
                ],
                Paint::default(),
                color,
                line_width.max(1.5),
                Dash::Solid,
            ));
        }
        Head::None => {}
    }
}

/// The C++ constant of a cross head's arms (not `FRAC_1_SQRT_2`: the scenes stay identical).
#[allow(
    clippy::approx_constant,
    reason = "the C++ value, for identical scenes"
)]
const CROSS_ARM: f64 = 0.7071;

/// A node's or link's style (`style`, `classDef`, `linkStyle`): colours already validated.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Style {
    pub fill: String,
    pub stroke: String,
    pub color: String,
    /// < 0: none.
    pub stroke_width: f64,
    pub dash: Option<Dash>,
    pub bold: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fill: String::new(),
            stroke: String::new(),
            color: String::new(),
            stroke_width: -1.0,
            dash: None,
            bold: false,
        }
    }
}

impl Style {
    pub fn new() -> Self {
        Self::default()
    }

    /// `other`'s properties over this one's.
    pub fn merge(&mut self, other: &Style) {
        if !other.fill.is_empty() {
            self.fill = other.fill.clone();
        }
        if !other.stroke.is_empty() {
            self.stroke = other.stroke.clone();
        }
        if !other.color.is_empty() {
            self.color = other.color.clone();
        }
        if other.stroke_width >= 0.0 {
            self.stroke_width = other.stroke_width;
        }
        if other.dash.is_some() {
            self.dash = other.dash;
        }
        self.bold = self.bold || other.bold;
    }
}

/// `fill:#f9f,stroke:#333,stroke-width:4px,color:#fff,stroke-dasharray: 5 5` (commas or
/// semicolons); unknown properties and invalid values dropped.
pub(crate) fn parse_style(text: &str) -> Style {
    let mut s = Style::new();
    // Commas separate properties, but not inside rgb(…).
    let mut parts = Vec::new();
    let mut depth = 0;
    let mut from = 0;
    for (i, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ',')))
    {
        if c == '(' {
            depth += 1;
        } else if c == ')' && depth > 0 {
            depth -= 1;
        } else if (c == ',' || c == ';') && depth == 0 {
            parts.push(&text[from..i]);
            from = i + c.len_utf8();
        }
    }
    for part in parts {
        let Some(colon) = part.find(':') else {
            continue;
        };
        let key = brulion_util::unicode::to_lower(part[..colon].trim());
        let mut value = part[colon + 1..].trim();
        if let Some(v) = value.strip_suffix("!important") {
            value = v.trim();
        }
        match key.as_str() {
            "fill" | "background" | "background-color" => s.fill = parse_css_color(value),
            "stroke" | "border-color" => s.stroke = parse_css_color(value),
            "color" => s.color = parse_css_color(value),
            "stroke-width" => {
                let v = value.strip_suffix("px").unwrap_or(value);
                if let Some(w) = brulion_qt::to_double(v.trim())
                    && w.is_finite()
                    && w >= 0.0
                {
                    s.stroke_width = w.min(12.0);
                }
            }
            "stroke-dasharray" => {
                s.dash = Some(if value == "0" || value == "none" {
                    Dash::Solid
                } else if value
                    .split(' ')
                    .find(|p| !p.is_empty())
                    .map_or(0.0, |v| brulion_qt::to_double(v).unwrap_or(0.0))
                    <= 3.0
                {
                    Dash::Dotted
                } else {
                    Dash::Dashed
                });
            }
            "font-weight" => s.bold = value == "bold" || qt::to_int_or_zero(value) >= 600,
            _ => {}
        }
    }
    s
}

/// A colour's channels, 0 … 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Default for Rgba {
    fn default() -> Self {
        Self {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        }
    }
}

/// "#rgb" and "#rgba" (one digit a channel, doubled), "#rrggbb" and "#rrggbbaa".
pub(crate) fn parse_hex(hex: &str) -> Option<Rgba> {
    let rest = hex.strip_prefix('#')?;
    let n = brulion_util::strings::utf16_len(rest);
    if !matches!(n, 3 | 4 | 6 | 8) || !rest.is_ascii() {
        return None;
    }
    let d: Vec<u32> = rest
        .chars()
        .map(|c| c.to_digit(16))
        .collect::<Option<_>>()?;
    let channel = |k: usize| {
        f64::from(if n <= 4 {
            d[k] * 17
        } else {
            d[2 * k] * 16 + d[2 * k + 1]
        }) / 255.0
    };
    Some(Rgba {
        r: channel(0),
        g: channel(1),
        b: channel(2),
        a: if n == 4 || n == 8 { channel(3) } else { 1.0 },
    })
}

pub(crate) fn to_hex(c: &Rgba, with_alpha: bool) -> String {
    let byte = |v: f64| ((v * 255.0).round() as i32).clamp(0, 255);
    let mut out = format!("#{:02x}{:02x}{:02x}", byte(c.r), byte(c.g), byte(c.b));
    if with_alpha {
        out.push_str(&format!("{:02x}", byte(c.a)));
    }
    out
}

/// `a` · (1 − t) + `b` · t.
pub(crate) fn mix(a: &str, b: &str, t: f64) -> String {
    let x = parse_hex(a).unwrap_or_default();
    let y = parse_hex(b).unwrap_or_default();
    to_hex(
        &Rgba {
            r: x.r + (y.r - x.r) * t,
            g: x.g + (y.g - x.g) * t,
            b: x.b + (y.b - x.b) * t,
            a: 1.0,
        },
        false,
    )
}

pub(crate) fn luminance(hex: &str) -> f64 {
    let c = parse_hex(hex).unwrap_or_default();
    let lin = |v: f64| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// A readable text colour on `fill`: one of `light`/`dark` by contrast.
pub(crate) fn text_on(fill: &str, dark: &str, light: &str) -> String {
    let l = luminance(fill);
    let contrast = |a: f64, b: f64| (a.max(b) + 0.05) / (a.min(b) + 0.05);
    if contrast(l, luminance(dark)) >= contrast(l, luminance(light)) {
        dark.to_owned()
    } else {
        light.to_owned()
    }
}

/// Is `c` (one UTF-16 unit's worth) a character of an identifier (letters of any script, digits,
/// `_`)?
pub(crate) fn is_id_char(c: char) -> bool {
    qt::is_letter_or_number(c) || c == '_' || qt::unit_is_nonspacing_mark(c)
}

pub(crate) fn make_error(code: ErrorCode, line: i32, detail: impl Into<String>) -> Error {
    Error {
        code,
        line,
        detail: detail.into(),
    }
}

/// A statement's text cut for an error message.
pub(crate) fn excerpt(text: &str) -> String {
    const MAX: usize = 60;
    if brulion_util::strings::utf16_len(text) <= MAX {
        text.to_owned()
    } else {
        qt::cut_to(text, MAX - 1)
    }
}

/// A colour from a diagram's style (`fill:#f9f`, `stroke:red`, `color:rgb(1,2,3)`): "#rgb",
/// "#rgba", "#rrggbb", "#rrggbbaa", rgb()/rgba() and the CSS colour names → "#rrggbb[aa]" (lower
/// case); "" for anything else (`transparent`/`none`: "#00000000").
pub fn parse_css_color(text: &str) -> String {
    static RGB: LazyLock<Regex> = LazyLock::new(|| {
        let s = r"[\t\n\x0B\x0C\r ]*";
        Regex::new(&format!(
            r"^rgba?\({s}([0-9]{{1,3}}){s}[, ]{s}([0-9]{{1,3}}){s}[, ]{s}([0-9]{{1,3}}){s}(?:[,/]{s}([0-9.]+)(%?){s})?\)$"
        ))
        .expect("valid pattern")
    });
    const NAMES: [(&str, &str); 75] = [
        ("black", "#000000"),
        ("white", "#ffffff"),
        ("red", "#ff0000"),
        ("green", "#008000"),
        ("blue", "#0000ff"),
        ("yellow", "#ffff00"),
        ("orange", "#ffa500"),
        ("purple", "#800080"),
        ("pink", "#ffc0cb"),
        ("gray", "#808080"),
        ("grey", "#808080"),
        ("silver", "#c0c0c0"),
        ("maroon", "#800000"),
        ("olive", "#808000"),
        ("lime", "#00ff00"),
        ("aqua", "#00ffff"),
        ("cyan", "#00ffff"),
        ("teal", "#008080"),
        ("navy", "#000080"),
        ("fuchsia", "#ff00ff"),
        ("magenta", "#ff00ff"),
        ("brown", "#a52a2a"),
        ("gold", "#ffd700"),
        ("beige", "#f5f5dc"),
        ("coral", "#ff7f50"),
        ("crimson", "#dc143c"),
        ("salmon", "#fa8072"),
        ("tomato", "#ff6347"),
        ("violet", "#ee82ee"),
        ("indigo", "#4b0082"),
        ("khaki", "#f0e68c"),
        ("lavender", "#e6e6fa"),
        ("plum", "#dda0dd"),
        ("orchid", "#da70d6"),
        ("tan", "#d2b48c"),
        ("chocolate", "#d2691e"),
        ("skyblue", "#87ceeb"),
        ("lightblue", "#add8e6"),
        ("lightgreen", "#90ee90"),
        ("lightgray", "#d3d3d3"),
        ("lightgrey", "#d3d3d3"),
        ("darkgray", "#a9a9a9"),
        ("darkgrey", "#a9a9a9"),
        ("darkblue", "#00008b"),
        ("darkgreen", "#006400"),
        ("darkred", "#8b0000"),
        ("darkorange", "#ff8c00"),
        ("lightyellow", "#ffffe0"),
        ("lightpink", "#ffb6c1"),
        ("steelblue", "#4682b4"),
        ("royalblue", "#4169e1"),
        ("seagreen", "#2e8b57"),
        ("forestgreen", "#228b22"),
        ("slategray", "#708090"),
        ("slategrey", "#708090"),
        ("whitesmoke", "#f5f5f5"),
        ("ivory", "#fffff0"),
        ("wheat", "#f5deb3"),
        ("turquoise", "#40e0d0"),
        ("mintcream", "#f5fffa"),
        ("aliceblue", "#f0f8ff"),
        ("honeydew", "#f0fff0"),
        ("mistyrose", "#ffe4e1"),
        ("linen", "#faf0e6"),
        ("peachpuff", "#ffdab9"),
        ("gainsboro", "#dcdcdc"),
        ("dimgray", "#696969"),
        ("dimgrey", "#696969"),
        ("firebrick", "#b22222"),
        ("goldenrod", "#daa520"),
        ("hotpink", "#ff69b4"),
        ("deepskyblue", "#00bfff"),
        ("dodgerblue", "#1e90ff"),
        ("limegreen", "#32cd32"),
        ("yellowgreen", "#9acd32"),
    ];
    let t = brulion_util::unicode::to_lower(text.trim());
    if t.is_empty() {
        return String::new();
    }
    if t.starts_with('#') {
        return parse_hex(&t).map_or_else(String::new, |c| to_hex(&c, c.a < 1.0));
    }
    if t == "transparent" || t == "none" {
        return "#00000000".to_owned();
    }
    if let Some(m) = RGB.captures(&t) {
        let channel = |n: usize| f64::from(255.min(qt::to_int_or_zero(&m[n]))) / 255.0;
        let mut c = Rgba {
            r: channel(1),
            g: channel(2),
            b: channel(3),
            a: 1.0,
        };
        if let Some(alpha) = m.get(4).map(|a| a.as_str()).filter(|a| !a.is_empty()) {
            let Some(mut a) = brulion_qt::to_double(alpha).filter(|a| a.is_finite()) else {
                return String::new();
            };
            if m.get(5).is_some_and(|p| !p.as_str().is_empty()) {
                a /= 100.0;
            }
            c.a = a.clamp(0.0, 1.0);
        }
        return to_hex(&c, c.a < 1.0);
    }
    NAMES
        .iter()
        .find(|(name, _)| *name == t)
        .map_or_else(String::new, |&(_, hex)| hex.to_owned())
}

/// A deterministic estimate of a sans-serif font (no font files): 0.56 em a character (wide
/// characters 1 em, bold 6 % wider), lines 1.25 em. The export's SVG and the tests use it.
pub fn approximate_metrics(font_size: f64) -> Metrics {
    Metrics {
        font_size,
        measure: Box::new(|line: &str, px: f64, bold: bool| {
            let mut w = 0.0;
            for ch in line.chars() {
                if qt::is_nonspacing_mark(ch) {
                    continue;
                }
                let c = u32::from(ch);
                // East Asian wide characters and emoji take a whole em.
                let wide = (0x1100..=0x115f).contains(&c)
                    || (0x2e80..=0xa4cf).contains(&c)
                    || (0xac00..=0xd7a3).contains(&c)
                    || (0xf900..=0xfaff).contains(&c)
                    || (0xfe30..=0xfe4f).contains(&c)
                    || (0xff00..=0xff60).contains(&c)
                    || (0x1f300..=0x1faff).contains(&c)
                    || (0x20000..=0x3fffd).contains(&c);
                let narrow = matches!(
                    ch,
                    'i' | 'l' | 'j' | '.' | ',' | '\'' | '|' | '!' | ':' | ';' | 'ł' | 'í'
                );
                let broad = matches!(ch, 'm' | 'w' | 'M' | 'W' | '@');
                w += if wide {
                    1.0
                } else if narrow {
                    0.3
                } else if broad {
                    0.85
                } else if ch.is_ascii_uppercase() {
                    0.66
                } else if ch == ' ' {
                    0.3
                } else {
                    0.56
                };
            }
            SizeF::new(w * px * if bold { 1.06 } else { 1.0 }, px * 1.25)
        }),
    }
}

/// The diagram type of `source` from its first statement (front matter, `%%` comments and
/// `%%{init}%%` directives skipped), and the keyword ("flowchart", "classDiagram", …).
pub fn detect_kind(source: &str) -> (Kind, String) {
    const OTHERS: [&str; 32] = [
        "classDiagram",
        "classDiagram-v2",
        "stateDiagram",
        "stateDiagram-v2",
        "erDiagram",
        "journey",
        "gantt",
        "quadrantChart",
        "requirementDiagram",
        "gitGraph",
        "C4Context",
        "C4Container",
        "C4Component",
        "C4Dynamic",
        "C4Deployment",
        "mindmap",
        "timeline",
        "zenuml",
        "sankey-beta",
        "sankey",
        "xychart-beta",
        "xychart",
        "block-beta",
        "block",
        "packet-beta",
        "packet",
        "kanban",
        "architecture-beta",
        "architecture",
        "radar-beta",
        "treemap-beta",
        "treemap",
    ];
    let st = statements(source, false, None);
    let Some(first) = st.first() else {
        return (Kind::Unknown, String::new());
    };
    let end = first
        .text
        .char_indices()
        .find(|&(_, c)| !(qt::is_letter_or_number(c) || c == '-' || c == '_'))
        .map_or(first.text.len(), |(i, _)| i);
    let word = &first.text[..end];
    let kind = match word {
        "graph" | "flowchart" | "flowchart-elk" => Kind::Flowchart,
        "sequenceDiagram" => Kind::Sequence,
        "pie" => Kind::Pie,
        w if OTHERS.contains(&w) => Kind::Unsupported,
        _ => return (Kind::Unknown, String::new()),
    };
    (kind, word.to_owned())
}

/// Parses and lays out `source` (the block's text between its fences).
pub fn render(source: &str, metrics: &Metrics) -> DiagramResult {
    let mut r = DiagramResult::default();
    if brulion_util::strings::utf16_len(source) > limits::MAX_SOURCE_BYTES {
        r.error = Some(make_error(ErrorCode::TooLarge, 0, "source"));
        return r;
    }
    (r.kind, r.type_name) = detect_kind(source);
    match r.kind {
        Kind::Unknown => {
            let st = statements(source, false, None);
            r.error = Some(make_error(
                if st.is_empty() {
                    ErrorCode::Empty
                } else {
                    ErrorCode::UnknownType
                },
                st.first().map_or(0, |s| s.line),
                "",
            ));
            return r;
        }
        // detect_kind never gives Extended: only render_extended reports it.
        Kind::Unsupported | Kind::Extended => {
            r.error = Some(make_error(ErrorCode::Unsupported, 0, r.type_name.clone()));
            return r;
        }
        Kind::Flowchart => {
            let parsed = match crate::flowchart::parse_flowchart(source) {
                Ok(p) => p,
                Err(e) => {
                    r.error = Some(e);
                    return r;
                }
            };
            let laid = match crate::flowchart::layout_flowchart(&parsed, metrics) {
                Ok(l) => l,
                Err(e) => {
                    r.error = Some(e);
                    return r;
                }
            };
            r.scene = crate::flowchart::draw_flowchart(&parsed, &laid, metrics);
        }
        Kind::Sequence => match crate::sequence::parse_sequence(source) {
            Ok(parsed) => r.scene = crate::sequence::draw_sequence(&parsed, metrics),
            Err(e) => {
                r.error = Some(e);
                return r;
            }
        },
        Kind::Pie => match crate::pie::parse_pie(source) {
            Ok(parsed) => r.scene = crate::pie::draw_pie(&parsed, metrics),
            Err(e) => {
                r.error = Some(e);
                return r;
            }
        },
    }
    // A drawing beyond any screen (a chain of long links, thousands of `else`): reported, not
    // drawn.
    if !(r.scene.size.width <= limits::MAX_SCENE_EXTENT
        && r.scene.size.height <= limits::MAX_SCENE_EXTENT)
    {
        r.scene = Scene::default();
        r.error = Some(make_error(ErrorCode::TooLarge, 0, "size"));
    }
    r
}
