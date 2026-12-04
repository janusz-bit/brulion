//! The SVG reading Atrament's vector pictures share (`src/atrament/scene/svgreader_p.h`): a subset
//! of XML (tags and their attributes, entities decoded; comments, declarations and text left out),
//! SVG's numbers, and the basic shapes as vector paths. Internal: icons (VectorIcon) and documents
//! (SvgDocument) read through it. Positions are bytes; every delimiter is ASCII, so a slice at one
//! is at a character boundary.

use atrament_base::{Point, Rect, pt};

use crate::vectoricon::parse_svg_path_data;
use crate::vectorpath::VectorPath;

pub(crate) fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

fn is_digit(c: u8) -> bool {
    c.is_ascii_digit()
}

/// Digits at `i` (moved past them) as a whole number.
fn digits_value(s: &[u8], i: &mut usize) -> f64 {
    let mut value = 0.0f64;
    while *i < s.len() && is_digit(s[*i]) {
        value = value * 10.0 + (s[*i] - b'0') as f64;
        *i += 1;
    }
    value
}

/// [.digits] at `i`: the fraction they make.
fn fraction_value(s: &[u8], i: &mut usize) -> f64 {
    let mut value = 0.0f64;
    if *i >= s.len() || s[*i] != b'.' {
        return value;
    }
    *i += 1;
    let mut scale = 0.1f64;
    while *i < s.len() && is_digit(s[*i]) {
        value += (s[*i] - b'0') as f64 * scale;
        *i += 1;
        scale /= 10.0;
    }
    value
}

/// [-|+] at `i`: -1 or 1.
fn sign_at(s: &[u8], i: &mut usize) -> f64 {
    let c = s.get(*i).copied();
    if c == Some(b'-') || c == Some(b'+') {
        *i += 1;
    }
    if c == Some(b'-') { -1.0 } else { 1.0 }
}

/// [e [sign] digits] at `i`: the power of ten it makes (its exponent bounded).
fn exponent_value(s: &[u8], i: &mut usize) -> f64 {
    if *i >= s.len() || (s[*i] != b'e' && s[*i] != b'E') {
        return 1.0;
    }
    *i += 1;
    let sign = sign_at(s, i);
    let mut exponent = 0i32;
    while *i < s.len() && is_digit(s[*i]) && exponent < 400 {
        exponent = exponent * 10 + (s[*i] - b'0') as i32;
        *i += 1;
    }
    10.0f64.powf(sign * exponent as f64)
}

/// The value of an SVG number the scanner checked ([sign] digits [. digits] [e [sign] digits]),
/// computed as the C++ does (digit by digit in doubles), so both read the same floats.
pub(crate) fn decimal_value(s: &[u8]) -> f64 {
    let mut i = 0;
    let sign = sign_at(s, &mut i);
    let whole = digits_value(s, &mut i);
    let value = whole + fraction_value(s, &mut i);
    sign * value * exponent_value(s, &mut i)
}

/// A cursor over path data or a list of numbers.
pub(crate) struct Numbers<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> Numbers<'a> {
    pub fn new(s: &'a str) -> Self {
        Numbers {
            s: s.as_bytes(),
            i: 0,
        }
    }

    pub fn skip_separators(&mut self) {
        while self.i < self.s.len() && (is_space(self.s[self.i]) || self.s[self.i] == b',') {
            self.i += 1;
        }
    }
    pub fn at_end(&mut self) -> bool {
        self.skip_separators();
        self.i >= self.s.len()
    }
    /// The next character without taking it (0 at the end).
    pub fn peek(&mut self) -> u8 {
        self.skip_separators();
        self.s.get(self.i).copied().unwrap_or(0)
    }
    pub fn take(&mut self) -> u8 {
        match self.s.get(self.i) {
            Some(&c) => {
                self.i += 1;
                c
            }
            None => 0,
        }
    }
    /// Whether a number starts here.
    pub fn number_ahead(&mut self) -> bool {
        let c = self.peek();
        is_digit(c) || c == b'-' || c == b'+' || c == b'.'
    }
    /// SVG's number: [sign] digits [. digits] [e [sign] digits], or [sign] . digits …
    pub fn number(&mut self) -> Option<f32> {
        self.skip_separators();
        let s = self.s;
        let start = self.i;
        let mut i = self.i;
        if i < s.len() && (s[i] == b'-' || s[i] == b'+') {
            i += 1;
        }
        let digits_start = i;
        while i < s.len() && is_digit(s[i]) {
            i += 1;
        }
        let mut digits = i > digits_start;
        if i < s.len() && s[i] == b'.' {
            i += 1;
            let fraction = i;
            while i < s.len() && is_digit(s[i]) {
                i += 1;
            }
            digits = digits || i > fraction;
        }
        if !digits {
            return None;
        }
        if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
            let mut j = i + 1;
            if j < s.len() && (s[j] == b'-' || s[j] == b'+') {
                j += 1;
            }
            let exp_digits = j;
            while j < s.len() && is_digit(s[j]) {
                j += 1;
            }
            if j > exp_digits {
                i = j;
            }
        }
        let value = decimal_value(&s[start..i]) as f32;
        if !value.is_finite() {
            return None;
        }
        self.i = i;
        Some(value)
    }
    /// An arc's flag: one character, '0' or '1', separators optional around it.
    pub fn flag(&mut self) -> Option<bool> {
        self.skip_separators();
        match self.s.get(self.i) {
            Some(&c @ (b'0' | b'1')) => {
                self.i += 1;
                Some(c == b'1')
            }
            _ => None,
        }
    }
}

// --- the XML subset ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub(crate) struct Attribute<'a> {
    pub name: &'a str,
    /// Entities &amp; &lt; &gt; &quot; &apos; decoded.
    pub value: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Tag<'a> {
    pub name: &'a str,
    pub attributes: Vec<Attribute<'a>>,
    /// </name>
    pub closing: bool,
    /// <name … />
    pub self_closing: bool,
}

impl Tag<'_> {
    pub fn value(&self, key: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|a| a.name == key)
            .map(|a| a.value.as_str())
    }
}

/// The character of one of XML's five entities (its name between & and ;).
fn entity_char(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => None,
    }
}

pub(crate) fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut copied = 0; // bytes of `s` already in `out`
    let mut i = 0;
    let b = s.as_bytes();
    while i < b.len() {
        if b[i] == b'&'
            && let Some(semi) = s[i..].find(';').map(|k| i + k)
            && let Some(c) = entity_char(&s[i + 1..semi])
        {
            out.push_str(&s[copied..i]);
            out.push(c);
            i = semi + 1;
            copied = i;
            continue;
        }
        i += 1;
    }
    out.push_str(&s[copied..]);
    out
}

fn find_from(s: &str, from: usize, needle: &str) -> Option<usize> {
    s.get(from..)?.find(needle).map(|k| from + k)
}

/// A comment, declaration or processing instruction at `lt`: Some(where its end is, None:
/// never); None when the tag there is none of them.
fn markup_end(s: &str, lt: usize) -> Option<Option<usize>> {
    if s[lt..].starts_with("<!--") {
        return Some(find_from(s, lt + 4, "-->"));
    }
    match s.as_bytes().get(lt + 1) {
        Some(b'?' | b'!') => Some(find_from(s, lt, ">")),
        _ => None,
    }
}

fn skip_spaces(s: &[u8], j: &mut usize) {
    while *j < s.len() && is_space(s[*j]) {
        *j += 1;
    }
}

/// A name at `j` (moved past it): up to a space, '=', '>', '/' or the end.
fn name_at<'a>(s: &'a str, j: &mut usize) -> &'a str {
    let start = *j;
    let b = s.as_bytes();
    while *j < b.len()
        && !matches!(
            b[*j],
            b' ' | b'\t' | b'\n' | b'\r' | 0x0c | b'=' | b'>' | b'/'
        )
    {
        *j += 1;
    }
    &s[start..*j]
}

/// A quoted value ("…" or '…') at `j`, moved past it.
fn quoted_at<'a>(s: &'a str, j: &mut usize) -> Option<&'a str> {
    let quote = *s.as_bytes().get(*j)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let end = find_from(s, *j + 1, if quote == b'"' { "\"" } else { "'" })?;
    let value = &s[*j + 1..end];
    *j = end + 1;
    Some(value)
}

/// One name="value" (or 'value') at `j`, moved past it; false when it is not one.
fn read_attribute<'a>(s: &'a str, j: &mut usize, tag: &mut Tag<'a>) -> bool {
    let key = name_at(s, j);
    skip_spaces(s.as_bytes(), j);
    if key.is_empty() || s.as_bytes().get(*j) != Some(&b'=') {
        return false;
    }
    *j += 1;
    skip_spaces(s.as_bytes(), j);
    match quoted_at(s, j) {
        Some(value) => {
            tag.attributes.push(Attribute {
                name: key,
                value: decode_entities(value),
            });
            true
        }
        None => false,
    }
}

/// The tag's end (">" or "/>") at `j`: true, `j` past it.
fn tag_end(s: &str, j: &mut usize, tag: &mut Tag) -> bool {
    let rest = &s[*j..];
    let length = if rest.starts_with('>') {
        1
    } else if rest.starts_with("/>") {
        2
    } else {
        0
    };
    tag.self_closing = length == 2;
    *j += length;
    length > 0
}

/// The element tag at `lt`; None when malformed. `next`: past it.
fn read_tag<'a>(s: &'a str, lt: usize, next: &mut usize) -> Option<Tag<'a>> {
    let mut tag = Tag::default();
    let mut j = lt + 1;
    if s.as_bytes().get(j) == Some(&b'/') {
        tag.closing = true;
        j += 1;
    }
    tag.name = name_at(s, &mut j);
    if tag.name.is_empty() {
        return None;
    }
    skip_spaces(s.as_bytes(), &mut j);
    while j < s.len() {
        if tag_end(s, &mut j, &mut tag) {
            *next = j;
            return Some(tag);
        }
        if !read_attribute(s, &mut j, &mut tag) {
            return None;
        }
        skip_spaces(s.as_bytes(), &mut j);
    }
    None // (not ended)
}

/// The tags of a document in order (comments, declarations, processing instructions and text
/// left out); stops at the first malformed tag.
pub(crate) fn read_tags(s: &str) -> Vec<Tag<'_>> {
    let mut tags = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let Some(lt) = find_from(s, i, "<") else {
            break;
        };
        if let Some(end) = markup_end(s, lt) {
            match end {
                Some(end) => {
                    i = end;
                    continue;
                }
                None => break,
            }
        }
        match read_tag(s, lt, &mut i) {
            Some(tag) => tags.push(tag),
            None => break,
        }
    }
    tags
}

/// A number attribute (its first number), else `fallback`.
pub(crate) fn attribute(tag: &Tag, key: &str, fallback: f32) -> f32 {
    match tag.value(key) {
        Some(v) => Numbers::new(v).number().unwrap_or(fallback),
        None => fallback,
    }
}

/// A list of points ("x,y x,y …"), up to the first that is not one.
pub(crate) fn point_list(text: &str) -> Vec<Point> {
    let mut points = Vec::new();
    let mut n = Numbers::new(text);
    while !n.at_end() {
        let Some(x) = n.number() else { break };
        let Some(y) = n.number() else { break };
        points.push(pt(x, y));
    }
    points
}

/// A basic shape (path, rect, circle, ellipse, line, polyline, polygon): whether `name` is one.
pub(crate) fn is_shape(name: &str) -> bool {
    matches!(
        name,
        "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon"
    )
}

fn rect_path(tag: &Tag, path: &mut VectorPath) {
    let w = attribute(tag, "width", 0.0);
    let h = attribute(tag, "height", 0.0);
    let mut rx = attribute(tag, "rx", -1.0);
    let mut ry = attribute(tag, "ry", -1.0);
    if rx < 0.0 {
        rx = ry;
    }
    if ry < 0.0 {
        ry = rx;
    }
    path.add_rect(
        Rect::from_xywh(attribute(tag, "x", 0.0), attribute(tag, "y", 0.0), w, h),
        rx.max(0.0),
        ry.max(0.0),
    );
}

/// The points as lines; how many there are.
fn poly_path(tag: &Tag, path: &mut VectorPath) -> usize {
    let Some(pts) = tag.value("points") else {
        return 0;
    };
    let points = point_list(pts);
    for (i, p) in points.iter().enumerate() {
        if i == 0 {
            path.move_to(*p);
        } else {
            path.line_to(*p);
        }
    }
    if tag.name == "polygon" && !points.is_empty() {
        path.close();
    }
    points.len()
}

/// The shape's outline into `path` (in its units); `commands` grows by the path data's size or the
/// number of points. False for a line, which has no inside (never filled).
pub(crate) fn shape_path(tag: &Tag, path: &mut VectorPath, commands: &mut usize) -> bool {
    let name = tag.name;
    let d = if name == "path" { tag.value("d") } else { None };
    if let Some(d) = d {
        *commands += d.len() / 2;
        let _ = parse_svg_path_data(d, path);
    } else if name == "rect" {
        rect_path(tag, path);
    } else if name == "circle" || name == "ellipse" {
        let r = attribute(tag, "r", 0.0);
        let circle = name == "circle";
        path.add_ellipse(
            pt(attribute(tag, "cx", 0.0), attribute(tag, "cy", 0.0)),
            if circle { r } else { attribute(tag, "rx", 0.0) },
            if circle { r } else { attribute(tag, "ry", 0.0) },
        );
    } else if name == "line" {
        path.move_to(pt(attribute(tag, "x1", 0.0), attribute(tag, "y1", 0.0)));
        path.line_to(pt(attribute(tag, "x2", 0.0), attribute(tag, "y2", 0.0)));
        return false; // a line has no inside
    } else {
        *commands += poly_path(tag, path); // polyline, polygon
    }
    true
}

/// A viewBox ("x y width height", a positive size); None when it is not one.
pub(crate) fn parse_view_box(text: &str) -> Option<Rect> {
    let mut n = Numbers::new(text);
    let x = n.number()?;
    let y = n.number()?;
    let w = n.number()?;
    let h = n.number()?;
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    Some(Rect::from_xywh(x, y, w, h))
}

/// The <svg> element's viewBox, else its width × height, else `fallback_side` square.
pub(crate) fn view_box_of(svg: &Tag, fallback_side: f32) -> Rect {
    if let Some(vb) = svg.value("viewBox").and_then(parse_view_box) {
        return vb;
    }
    let w = attribute(svg, "width", fallback_side);
    let h = attribute(svg, "height", fallback_side);
    Rect::from_xywh(
        0.0,
        0.0,
        if w > 0.0 { w } else { fallback_side },
        if h > 0.0 { h } else { fallback_side },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tst_atrament_svgdocument's entitiesDecoded: an attribute's &amp; &lt; &gt; &quot; &apos;
    /// decoded, any other left as written.
    #[test]
    fn entities_decoded() {
        assert_eq!(
            decode_entities("a &amp; b &lt;c&gt; &quot;d&quot; &apos;e&apos;"),
            "a & b <c> \"d\" 'e'"
        );
        assert_eq!(
            decode_entities("&unknown; &#38; & end &"),
            "&unknown; &#38; & end &"
        );
        assert_eq!(decode_entities(""), "");
        assert_eq!(decode_entities("źdźbło &amp; ąę"), "źdźbło & ąę");
        // In a document: an attribute's value read through them.
        let tags = read_tags("<svg><a title='Tom &amp; Jerry'/></svg>");
        assert_eq!(tags.len(), 3);
        assert_eq!(tags[1].value("title"), Some("Tom & Jerry"));
    }

    #[test]
    fn numbers_as_the_cpp_reads_them() {
        let mut n = Numbers::new("1e2 -.5+3 4.25e-1 1e 7");
        assert_eq!(n.number(), Some(100.0));
        assert_eq!(n.number(), Some(-0.5));
        assert_eq!(n.number(), Some(3.0));
        assert_eq!(n.number(), Some(0.425));
        assert_eq!(n.number(), Some(1.0)); // an exponent without digits is not one
        assert!(n.number().is_none()); // the "e" left
        assert!(Numbers::new("1e400").number().is_none()); // not finite
        assert!(Numbers::new("-").number().is_none());
    }
}
