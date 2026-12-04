//! SVG documents a note embeds (`src/atrament/scene/svgdocument.h`, docs/ATRAMENT.md "M5: Qt Quick
//! out"): what a browser's <img> draws of an SVG file, as far as Atrament draws it too — the basic
//! shapes and paths with their own fill and stroke colours, their opacities (multiplied down the
//! tree), transforms (matrix, translate, scale, rotate, skewX, skewY), the document's size (width /
//! height, else the viewBox's, else 300 × 150 as an <img>'s) and preserveAspectRatio, the
//! presentation as attributes or as inline style.
//!
//! Anything beyond that subset makes the document not supported — the caller shows the file's
//! card, never a wrong picture: text, paint servers, <use>, <image>, filters, masks and clips, CSS
//! in <style>, <foreignObject>, nested <svg>, any other element, a colour or transform it cannot
//! read, more path data than MAX_PATH_COMMANDS — and always scripts and references outside the
//! document.

use std::sync::Arc;

use atrament_base::{BLACK, Color, FillRule, Point, Rect, Size, fclamp, fmax, fmin, pt, rgb, size};

use crate::scene::{ContentMask, PathBuilder, PathPrimitive};
use crate::svgreader::{Numbers, Tag, is_shape, is_space, parse_view_box, read_tags, shape_path};
use crate::vectorpath::{
    LineCap, LineJoin, PathTransform, StrokeStyle, VectorPath, fill_contours, stroke_contours,
};

/// A 2D affine transform: p → (a x + c y + e, b x + d y + f), SVG's matrix(a b c d e f).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Default for Affine {
    fn default() -> Self {
        Affine::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0)
    }
}

impl Affine {
    pub const fn new(a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) -> Self {
        Affine { a, b, c, d, e, f }
    }
    pub fn apply(&self, p: Point) -> Point {
        pt(
            self.a * p.x + self.c * p.y + self.e,
            self.b * p.x + self.d * p.y + self.f,
        )
    }
    /// This transform, then `o`.
    pub fn then(&self, o: &Affine) -> Affine {
        Affine::new(
            o.a * self.a + o.c * self.b,
            o.b * self.a + o.d * self.b,
            o.a * self.c + o.c * self.d,
            o.b * self.c + o.d * self.d,
            o.a * self.e + o.c * self.f + o.e,
            o.b * self.e + o.d * self.f + o.f,
        )
    }
    /// How much it stretches at most (for the flattening's tolerance).
    pub fn max_scale(&self) -> f32 {
        fmax(self.a.hypot(self.b), self.c.hypot(self.d))
    }
}

#[derive(Clone, Debug, Default)]
pub struct SvgShape {
    /// In its own user units.
    pub path: VectorPath,
    /// To the viewBox's units.
    pub transform: Affine,
    pub filled: bool,
    pub fill: Color,
    /// The fill's (a stroke's outline is always non-zero).
    pub fill_rule: FillRule,
    pub stroked: bool,
    pub stroke: Color,
    /// In its own units.
    pub style: StrokeStyle,
}

/// preserveAspectRatio: x and y alignment (0 min, 0.5 mid, 1 max), none, slice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub align_x: f32,
    pub align_y: f32,
    pub none: bool,
    pub slice: bool,
}

impl Default for Fit {
    fn default() -> Self {
        Fit {
            align_x: 0.5,
            align_y: 0.5,
            none: false,
            slice: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SvgDocument {
    size: Size,
    view_box: Rect,
    fit: Fit,
    shapes: Vec<SvgShape>,
    unsupported: String,
}

impl Default for SvgDocument {
    fn default() -> Self {
        SvgDocument {
            size: size(300.0, 150.0),
            view_box: Rect::default(),
            fit: Fit::default(),
            shapes: Vec::new(),
            unsupported: String::new(),
        }
    }
}

// --- colours ---------------------------------------------------------------------------------

/// CSS's colour keywords most drawings use; another keyword is not read (the document is not
/// supported, never a wrong colour).
const COLOURS: &[(&str, u32)] = &[
    ("black", 0x000000),
    ("silver", 0xc0c0c0),
    ("gray", 0x808080),
    ("grey", 0x808080),
    ("white", 0xffffff),
    ("maroon", 0x800000),
    ("red", 0xff0000),
    ("purple", 0x800080),
    ("fuchsia", 0xff00ff),
    ("magenta", 0xff00ff),
    ("green", 0x008000),
    ("lime", 0x00ff00),
    ("olive", 0x808000),
    ("yellow", 0xffff00),
    ("navy", 0x000080),
    ("blue", 0x0000ff),
    ("teal", 0x008080),
    ("aqua", 0x00ffff),
    ("cyan", 0x00ffff),
    ("orange", 0xffa500),
    ("darkgray", 0xa9a9a9),
    ("darkgrey", 0xa9a9a9),
    ("lightgray", 0xd3d3d3),
    ("lightgrey", 0xd3d3d3),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("gainsboro", 0xdcdcdc),
    ("whitesmoke", 0xf5f5f5),
    ("brown", 0xa52a2a),
    ("pink", 0xffc0cb),
    ("gold", 0xffd700),
    ("darkred", 0x8b0000),
    ("darkgreen", 0x006400),
    ("darkblue", 0x00008b),
    ("lightblue", 0xadd8e6),
    ("skyblue", 0x87ceeb),
    ("steelblue", 0x4682b4),
    ("royalblue", 0x4169e1),
    ("tomato", 0xff6347),
    ("coral", 0xff7f50),
    ("salmon", 0xfa8072),
    ("crimson", 0xdc143c),
    ("indigo", 0x4b0082),
    ("violet", 0xee82ee),
    ("tan", 0xd2b48c),
    ("beige", 0xf5f5dc),
    ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c),
];

/// SVG's white space trimmed (what is_space() takes).
fn trimmed(t: &str) -> &str {
    t.trim_matches(|c: char| c.is_ascii() && is_space(c as u8))
}

fn hex_colour(h: &str) -> Option<Color> {
    let n = h.len();
    if !matches!(n, 3 | 4 | 6 | 8) {
        return None;
    }
    let d: Vec<u32> = h
        .chars()
        .map(|c| match c {
            '0'..='9' | 'a'..='f' => c.to_digit(16),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let short = n < 6;
    let channel = |i: usize| {
        (if short {
            d[i] * 17
        } else {
            d[2 * i] * 16 + d[2 * i + 1]
        }) as f32
            / 255.0
    };
    Some(Color::new(
        channel(0),
        channel(1),
        channel(2),
        if n == 4 || n == 8 { channel(3) } else { 1.0 },
    ))
}

/// rgb(r, g, b) / rgba(r, g, b, a): channels 0–255 or percentages, alpha 0–1.
fn functional_colour(args: &str) -> Option<Color> {
    let mut n = Numbers::new(args);
    let mut c = [0.0f32; 4];
    let mut count = 0;
    while !n.at_end() {
        let v = if count < 4 { n.number() } else { None }?;
        let percent = n.peek() == b'%';
        if percent {
            n.take();
        }
        c[count] = if count < 3 {
            if percent { v / 100.0 } else { v / 255.0 }
        } else {
            v
        };
        count += 1;
    }
    if count < 3 {
        return None;
    }
    Some(Color::new(
        fclamp(c[0], 0.0, 1.0),
        fclamp(c[1], 0.0, 1.0),
        fclamp(c[2], 0.0, 1.0),
        if count > 3 {
            fclamp(c[3], 0.0, 1.0)
        } else {
            1.0
        },
    ))
}

/// A colour value: a keyword, #hex, rgb()/rgba(), currentColor (black: an <img> has no colour of
/// its own); None when not read.
fn parse_colour(value: &str) -> Option<Color> {
    let v = trimmed(value).to_ascii_lowercase();
    if let Some(h) = v.strip_prefix('#') {
        return hex_colour(h);
    }
    if (v.starts_with("rgb(") || v.starts_with("rgba(")) && v.ends_with(')') {
        let open = v.find('(').expect("checked");
        return functional_colour(&v[open + 1..v.len() - 1]);
    }
    if v == "currentcolor" {
        return Some(BLACK);
    }
    COLOURS.iter().find(|(n, _)| *n == v).map(|(_, c)| rgb(*c))
}

// --- transforms ------------------------------------------------------------------------------

fn radians(degrees: f32) -> f32 {
    degrees * std::f32::consts::PI / 180.0
}

/// A skew along x (or y): the tangent of its angle in the matrix.
fn skew(degrees: f32, along_x: bool) -> Affine {
    let t = radians(degrees).tan();
    if along_x {
        Affine::new(1.0, 0.0, t, 1.0, 0.0, 0.0)
    } else {
        Affine::new(1.0, t, 0.0, 1.0, 0.0, 0.0)
    }
}

/// rotate(a) or about (cx, cy): translate(cx cy) rotate(a) translate(−cx −cy).
fn rotate_of(v: &[f32]) -> Affine {
    let (c, s) = (radians(v[0]).cos(), radians(v[0]).sin());
    let r = Affine::new(c, s, -s, c, 0.0, 0.0);
    if v.len() == 1 {
        return r;
    }
    Affine::new(1.0, 0.0, 0.0, 1.0, -v[1], -v[2])
        .then(&r)
        .then(&Affine::new(1.0, 0.0, 0.0, 1.0, v[1], v[2]))
}

/// One transform function with its numbers; None for a wrong count or name.
fn transform_function(name: &str, v: &[f32]) -> Option<Affine> {
    let second = |fallback: f32| if v.len() >= 2 { v[1] } else { fallback };
    match (name, v.len()) {
        ("matrix", 6) => Some(Affine::new(v[0], v[1], v[2], v[3], v[4], v[5])),
        ("translate", 1..=2) => Some(Affine::new(1.0, 0.0, 0.0, 1.0, v[0], second(0.0))),
        ("scale", 1..=2) => Some(Affine::new(v[0], 0.0, 0.0, second(v[0]), 0.0, 0.0)),
        ("skewX", 1) => Some(skew(v[0], true)),
        ("skewY", 1) => Some(skew(v[0], false)),
        ("rotate", 1 | 3) => Some(rotate_of(v)),
        _ => None,
    }
}

/// Every number of `text`; None when something else is there.
fn numbers_of(text: &str) -> Option<Vec<f32>> {
    let mut n = Numbers::new(text);
    let mut values = Vec::new();
    while !n.at_end() {
        values.push(n.number()?);
    }
    Some(values)
}

/// A transform list ("translate(10 20) rotate(45)"): applied right to left to the points (the last
/// function first); None when any part is not read.
fn parse_transform(text: &str) -> Option<Affine> {
    let separators = |c: char| matches!(c, ',' | ' ' | '\t' | '\n' | '\r' | '\x0c');
    let mut total = Affine::default();
    let mut i = text.find(|c: char| !separators(c));
    while let Some(start) = i {
        let open = text[start..].find('(').map(|k| start + k);
        let close = text[start..].find(')').map(|k| start + k);
        let (Some(open), Some(close)) = (open, close) else {
            return None;
        };
        if close < open {
            return None;
        }
        let values = numbers_of(&text[open + 1..close]);
        let name = trimmed(&text[start..open]);
        let f = transform_function(name, &values?)?;
        total = f.then(&total); // (the later function applies first)
        i = text[close + 1..]
            .find(|c: char| !separators(c))
            .map(|k| close + 1 + k);
    }
    Some(total)
}

// --- the document ----------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
struct Paint {
    on: bool,
    colour: Color,
}

/// What a shape inherits from the elements around it.
#[derive(Clone, Debug)]
struct State {
    fill: Paint,
    stroke: Paint,
    opacity: f32,
    fill_opacity: f32,
    stroke_opacity: f32,
    fill_rule: FillRule,
    style: StrokeStyle,
    transform: Affine,
}

impl Default for State {
    fn default() -> Self {
        State {
            fill: Paint {
                on: true,
                colour: BLACK,
            }, // SVG's initial fill
            stroke: Paint::default(),
            opacity: 1.0,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            fill_rule: FillRule::NonZero,
            style: StrokeStyle::default(),
            transform: Affine::default(),
        }
    }
}

/// Elements whose content is never drawn and which change nothing by being there.
fn is_inert(name: &str) -> bool {
    matches!(name, "title" | "desc" | "metadata" | "defs")
}

fn number(text: &str, fallback: f32) -> f32 {
    Numbers::new(text).number().unwrap_or(fallback)
}

/// An <img>'s size of the document: width and height, one of them and the viewBox's ratio, the
/// viewBox's size, else 300 × 150.
fn document_size(w: Option<f32>, h: Option<f32>, view_box: Option<Rect>) -> Size {
    if w.is_none() && h.is_none() {
        return view_box.map_or(size(300.0, 150.0), |v| v.size);
    }
    let Some(view_box) = view_box else {
        return size(w.unwrap_or(300.0), h.unwrap_or(150.0));
    };
    let ratio = view_box.width() / view_box.height();
    let width = w.unwrap_or_else(|| h.expect("one given") * ratio);
    size(width, h.unwrap_or(width / ratio))
}

/// A length attribute in px (a unit-less number or "…px"); None for none or another unit.
fn length(value: Option<&str>) -> Option<f32> {
    let v = trimmed(value?);
    let mut n = Numbers::new(v);
    let x = n.number()?;
    if x < 0.0 || (!v.ends_with("px") && !n.at_end()) {
        return None;
    }
    Some(x)
}

struct Reader<'d> {
    doc: &'d mut SvgDocument,
    stack: Vec<State>,
    /// Depth inside an element whose content is not drawn.
    skipped: i32,
    commands: usize,
    seen_svg: bool,
}

impl Reader<'_> {
    fn reject(&mut self, why: &str) {
        if self.doc.unsupported.is_empty() {
            self.doc.unsupported = why.to_owned();
        }
    }

    /// A fill's or a stroke's paint.
    fn apply_paint(&mut self, v: &str, fill: bool, s: &mut State) {
        let p = if fill { &mut s.fill } else { &mut s.stroke };
        if v == "none" || v == "transparent" {
            p.on = false;
        } else if v.starts_with("url(") {
            self.reject("paint server");
        } else if let Some(c) = parse_colour(v) {
            *p = Paint {
                on: true,
                colour: c,
            };
        } else {
            self.reject("unknown colour");
        }
    }

    /// The stroke's width and shape (another key: nothing).
    fn apply_stroke(key: &str, v: &str, st: &mut StrokeStyle) {
        match key {
            "stroke-width" => st.width = fmax(0.0, number(v, st.width)),
            "stroke-linecap" => {
                st.cap = match v {
                    "round" => LineCap::Round,
                    "square" => LineCap::Square,
                    _ => LineCap::Butt,
                }
            }
            "stroke-linejoin" => {
                st.join = match v {
                    "round" => LineJoin::Round,
                    "bevel" => LineJoin::Bevel,
                    _ => LineJoin::Miter,
                }
            }
            "stroke-miterlimit" => st.miter_limit = fmax(1.0, number(v, st.miter_limit)),
            _ => {}
        }
    }

    /// An opacity multiplied in (another key: nothing).
    fn apply_opacity(key: &str, v: &str, s: &mut State) {
        let o = match key {
            "opacity" => &mut s.opacity,
            "fill-opacity" => &mut s.fill_opacity,
            "stroke-opacity" => &mut s.stroke_opacity,
            _ => return,
        };
        *o *= fclamp(number(v, 1.0), 0.0, 1.0);
    }

    /// A dash pattern (an odd list repeated, as SVG says) and where it starts.
    fn apply_dashes(&mut self, key: &str, v: &str, st: &mut StrokeStyle) {
        if key == "stroke-dashoffset" {
            st.dash_offset = number(v, 0.0);
        }
        if key != "stroke-dasharray" {
            return;
        }
        let d = if v == "none" {
            Some(Vec::new())
        } else {
            numbers_of(v)
        };
        match d {
            Some(d) if !d.iter().any(|&x| x < 0.0) => {
                st.dashes = d.clone();
                if d.len() % 2 == 1 {
                    st.dashes.extend_from_slice(&d);
                }
            }
            _ => self.reject(key),
        }
    }

    /// nonzero or evenodd; any other value is beyond the subset (never a wrong picture).
    fn apply_fill_rule(&mut self, v: &str, rule: &mut FillRule) {
        match v {
            "nonzero" => *rule = FillRule::NonZero,
            "evenodd" => *rule = FillRule::EvenOdd,
            _ => self.reject("fill-rule"),
        }
    }

    /// Values beyond the subset: filters, masks and clips (unless none), what hides an element.
    fn check_beyond(&mut self, key: &str, v: &str) {
        const BEYOND: &[(&str, &str)] = &[
            ("filter", ""),
            ("mask", ""),
            ("clip-path", ""),
            ("display", "none"),
            ("visibility", "hidden"),
            ("visibility", "collapse"),
        ];
        for (k, value) in BEYOND {
            if *k == key
                && (if value.is_empty() {
                    v != "none"
                } else {
                    v == *value
                })
            {
                self.reject(key);
            }
        }
    }

    /// One presentation property (as an attribute or in style="…").
    fn apply(&mut self, key: &str, value: &str, s: &mut State) {
        let v = trimmed(value);
        if key == "fill" || key == "stroke" {
            self.apply_paint(v, key == "fill", s);
        }
        if key == "fill-rule" {
            let mut rule = s.fill_rule;
            self.apply_fill_rule(v, &mut rule);
            s.fill_rule = rule;
        }
        Self::apply_opacity(key, v, s);
        Self::apply_stroke(key, v, &mut s.style);
        let mut style = std::mem::take(&mut s.style);
        self.apply_dashes(key, v, &mut style);
        s.style = style;
        self.check_beyond(key, v);
    }

    /// Scripts and references outside the document (a link's own href is no resource: allowed).
    fn check(&mut self, tag: &Tag, name: &str, value: &str) {
        let reference = name == "href" || name == "xlink:href";
        if name.starts_with("on") || value.to_ascii_lowercase().contains("javascript:") {
            self.reject("script");
        } else if (reference && !value.starts_with('#') && tag.name != "a")
            || (value.contains("url(") && !value.contains("url(#"))
        {
            self.reject("external reference");
        }
    }

    fn apply_transform(&mut self, text: &str, s: &mut State) {
        match parse_transform(text) {
            Some(t) => s.transform = t.then(&s.transform),
            None => self.reject("transform"),
        }
    }

    /// The element's presentation, its style="…" after its attributes; scripts and references.
    fn apply_tag(&mut self, tag: &Tag, s: &mut State) {
        for a in &tag.attributes {
            self.check(tag, a.name, &a.value);
            if a.name == "transform" {
                self.apply_transform(&a.value, s);
            } else if a.name != "style" {
                self.apply(a.name, &a.value, s);
            }
        }
        if let Some(style) = tag.value("style") {
            self.apply_style(style, s);
        }
    }

    fn apply_style(&mut self, style: &str, s: &mut State) {
        for decl in style.split(';') {
            if let Some(colon) = decl.find(':') {
                self.apply(trimmed(&decl[..colon]), &decl[colon + 1..], s);
            }
        }
    }

    fn root(&mut self, tag: &Tag) {
        let view_box = tag.value("viewBox").and_then(parse_view_box); // (unreadable: none)
        self.doc.size = document_size(
            length(tag.value("width")),
            length(tag.value("height")),
            view_box,
        );
        self.doc.view_box = view_box.unwrap_or(Rect::from_xywh(
            0.0,
            0.0,
            self.doc.size.width,
            self.doc.size.height,
        ));
        if let Some(par) = tag.value("preserveAspectRatio") {
            self.fit(par);
        }
    }

    fn fit(&mut self, text: &str) {
        let t = trimmed(text);
        let align = |axis: &str| match t.find(axis) {
            None => 0.5,
            Some(at) => {
                let rest = &t[at + axis.len()..];
                if rest.starts_with("Min") {
                    0.0
                } else if rest.starts_with("Max") {
                    1.0
                } else {
                    0.5
                }
            }
        };
        self.doc.fit = Fit {
            none: t.starts_with("none"),
            slice: t.contains("slice"),
            align_x: align("x"),
            align_y: align("Y"),
        };
    }

    fn shape(&mut self, tag: &Tag, s: &State) {
        let mut out = SvgShape::default();
        let has_inside = shape_path(tag, &mut out.path, &mut self.commands);
        out.transform = s.transform;
        out.filled = has_inside && s.fill.on;
        out.fill = s.fill.colour.faded_by(s.opacity * s.fill_opacity);
        out.fill_rule = s.fill_rule;
        out.stroked = s.stroke.on && s.style.width > 0.0;
        out.stroke = s.stroke.colour.faded_by(s.opacity * s.stroke_opacity);
        out.style = s.style.clone();
        if !out.path.is_empty() && (out.filled || out.stroked) {
            self.doc.shapes.push(out);
        }
    }

    fn read(&mut self, svg: &str) {
        for tag in read_tags(svg) {
            if tag.closing {
                self.close();
            } else if self.skipped > 0 {
                self.skip(&tag);
            } else {
                self.element(&tag);
            }
            if self.commands > SvgDocument::MAX_PATH_COMMANDS {
                self.reject("too many path commands"); // (a part of the picture would be wrong)
                break;
            }
        }
    }

    fn close(&mut self) {
        if self.skipped > 0 {
            self.skipped -= 1;
        } else {
            self.stack.pop();
        }
    }

    /// Inside an element whose content is not drawn.
    fn skip(&mut self, tag: &Tag) {
        self.skipped += if tag.self_closing { 0 } else { 1 };
        if matches!(tag.name, "script" | "style" | "foreignObject") {
            self.reject(tag.name); // (even inside <defs>: they act from anywhere)
        }
    }

    fn element(&mut self, tag: &Tag) {
        let name = tag.name;
        if name == "svg" {
            if self.seen_svg {
                self.reject("nested svg");
            } else {
                self.seen_svg = true;
                self.root(tag);
            }
        }
        if !self.seen_svg {
            return;
        }
        let mut s = self.stack.last().cloned().unwrap_or_default();
        self.apply_tag(tag, &mut s);
        if matches!(name, "svg" | "g" | "a") {
            if !tag.self_closing {
                self.stack.push(s);
            }
            return;
        }
        if is_shape(name) {
            self.shape(tag, &s);
        } else if !is_inert(name) {
            self.reject(name);
        }
        if !tag.self_closing {
            self.skipped += 1; // (a shape's children — <title> — and everything inside the rest)
        }
    }
}

/// The viewBox → box mapping of preserveAspectRatio.
fn fitting(view_box: Rect, b: Rect, fit: &Fit) -> Affine {
    let mut sx = b.width() / view_box.width();
    let mut sy = b.height() / view_box.height();
    if !fit.none {
        let s = if fit.slice {
            fmax(sx, sy)
        } else {
            fmin(sx, sy)
        };
        sx = s;
        sy = s;
    }
    let tx = b.left() + (b.width() - view_box.width() * sx) * fit.align_x - view_box.left() * sx;
    let ty = b.top() + (b.height() - view_box.height() * sy) * fit.align_y - view_box.top() * sy;
    Affine::new(sx, 0.0, 0.0, sy, tx, ty)
}

/// The primitive's points through `t`, its bounds again, into `out` (unless it has none).
fn add_transformed(out: &mut Vec<PathPrimitive>, mut p: PathPrimitive, t: &Affine) {
    if p.points.is_empty() {
        return;
    }
    let (mut l, mut tp, mut r, mut b) = (1e30f32, 1e30f32, -1e30f32, -1e30f32);
    for q in &mut p.points {
        *q = t.apply(*q);
        l = fmin(l, q.x);
        tp = fmin(tp, q.y);
        r = fmax(r, q.x);
        b = fmax(b, q.y);
    }
    p.bounds = Rect::from_ltrb(l, tp, r, b);
    out.push(p);
}

impl SvgDocument {
    pub const MAX_SVG_BYTES: usize = 4 * 1024 * 1024;
    pub const MAX_PATH_COMMANDS: usize = 200000;

    /// The document of an SVG file's text; None when it holds no <svg> or is larger than
    /// MAX_SVG_BYTES.
    pub fn parse(svg: &str) -> Option<Arc<SvgDocument>> {
        if svg.len() > Self::MAX_SVG_BYTES {
            return None;
        }
        let mut doc = SvgDocument::default();
        let mut reader = Reader {
            doc: &mut doc,
            stack: Vec::new(),
            skipped: 0,
            commands: 0,
            seen_svg: false,
        };
        reader.read(svg);
        if !reader.seen_svg {
            return None;
        }
        Some(Arc::new(doc))
    }

    /// False: something beyond the subset (unsupported() says what) — show the file's card.
    pub fn supported(&self) -> bool {
        self.unsupported.is_empty()
    }
    pub fn unsupported(&self) -> &str {
        &self.unsupported
    }
    /// Its size in CSS px, as an <img> of it would be without a size of its own.
    pub fn size(&self) -> Size {
        self.size
    }
    pub fn view_box(&self) -> Rect {
        self.view_box
    }
    pub fn fit(&self) -> Fit {
        self.fit
    }
    pub fn shapes(&self) -> &[SvgShape] {
        &self.shapes
    }

    /// The picture fitted into `b` (device px) as preserveAspectRatio says, cut to it: each
    /// shape's fill and then its stroke, in document order, their colours set (one with no points
    /// left out).
    pub fn paint(&self, b: Rect) -> Vec<PathPrimitive> {
        let mut out = Vec::new();
        if b.is_empty() || self.view_box.is_empty() {
            return out;
        }
        let to_box = fitting(self.view_box, b, &self.fit);
        let mask = ContentMask::new(b);
        for s in &self.shapes {
            let t = s.transform.then(&to_box);
            let tolerance = 0.2 / fmax(1e-3, t.max_scale());
            let contours = s.path.flatten(&PathTransform::default(), tolerance);
            if s.filled {
                let mut builder = PathBuilder::new();
                fill_contours(&contours, &mut builder);
                let mut fill = builder.build(s.fill, mask);
                fill.fill_rule = s.fill_rule;
                add_transformed(&mut out, fill, &t);
            }
            if s.stroked {
                let mut builder = PathBuilder::new();
                stroke_contours(&contours, &s.style, &mut builder, tolerance);
                add_transformed(&mut out, builder.build(s.stroke, mask), &t);
            }
        }
        out
    }
}
