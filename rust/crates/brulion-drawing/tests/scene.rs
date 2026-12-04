//! The rows of `tests/core/drawing/tst_drawing.cpp` about the scene and the files: zlib, the SVG
//! payload, Excalidraw's own fixtures (`tests/data/drawing/`), elements Brulion does not draw,
//! the SVG Brulion writes (themes, the golden `auto_theme.svg`, hostile colours), the dark copy
//! of another program's SVG, a picture with a scene embedded, and malformed or random input.
//! (`tests/drawing.rs` holds the numbers, the outline and the palette.)

use std::collections::HashSet;
use std::time::Instant;

use brulion_drawing::excalidraw::*;
use brulion_drawing::palette::*;
use brulion_drawing::qjson::{array_eq, object_eq, value_eq};
use brulion_drawing::svgwrite::*;
use brulion_drawing::xml::dark_svg;
use brulion_drawing::*;
use brulion_qtjson::{Object, Value};
use rand::{Rng, SeedableRng};

// ---- helpers (the C++ test's anonymous namespace) ----

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../../tests/data/drawing/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|e| panic!("missing fixture {path}: {e}"))
}

fn wavy_stroke(id: &str, x0: f64, y0: f64, n: i32, pressure: bool) -> Element {
    let mut s = Element {
        id: id.into(),
        ..Default::default()
    };
    for i in 0..n {
        let fi = f64::from(i);
        s.points.push(StrokePoint {
            x: x0 + fi * 4.0,
            y: y0 + 12.0 * (fi / 3.0).sin(),
            pressure: if pressure {
                0.2 + 0.6 * fi / f64::from(1.max(n - 1))
            } else {
                0.5
            },
        });
    }
    s.simulate_pressure = !pressure;
    normalize_stroke(&mut s);
    s.seed = 7;
    s.version_nonce = 11;
    s.updated = 1761568000000;
    s
}

fn svg_of(d: &Drawing) -> Vec<u8> {
    to_svg(d, &SvgOptions::default())
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() {
        return (from <= hay.len()).then_some(from);
    }
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

fn contains(hay: &[u8], needle: impl AsRef<[u8]>) -> bool {
    find(hay, needle.as_ref(), 0).is_some()
}

/// `QByteArray::count(needle)` (overlapping, as Qt counts).
fn count(hay: &[u8], needle: &[u8]) -> usize {
    let mut n = 0;
    let mut from = 0;
    while let Some(at) = find(hay, needle, from) {
        n += 1;
        from = at + 1;
    }
    n
}

fn head(bytes: &[u8]) -> &[u8] {
    &bytes[..bytes.len().min(HEAD_BYTES)]
}

fn b64(bytes: &[u8]) -> Vec<u8> {
    brulion_drawing::base64::encode(bytes).into_bytes()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A drawing of an ink stroke and a highlighter stroke under it, on lined paper (svgAutoGolden).
fn two_strokes() -> Drawing {
    let mut d = Drawing {
        background: Background::Lines,
        ..Default::default()
    };
    d.strokes = vec![
        wavy_stroke("atrament", 20.0, 40.0, 24, false),
        wavy_stroke("zakreślacz", 16.0, 84.0, 26, false),
    ];
    d.strokes[1].tool = Tool::Highlighter;
    d.strokes[1].color = "#ffd43b".into();
    d.strokes[1].opacity = 40;
    d.strokes[1].width = 5.0;
    d
}

/// A scene of one freehand stroke of `points` points [0,0] (a hostile file).
fn freedraw_scene(points: usize) -> Vec<u8> {
    let mut out = r#"{"type":"excalidraw","version":2,"elements":[{"type":"freedraw","id":"ź","x":0,"y":0,"points":["#
        .as_bytes()
        .to_vec();
    out.reserve(points * 6 + 8);
    for i in 0..points {
        out.extend_from_slice(if i > 0 { b",[0,0]" } else { b"[0,0]" });
    }
    out.extend_from_slice(b"]}]}");
    out
}

/// A scene of `count` empty elements (a hostile file).
fn empty_elements_scene(count: usize) -> Vec<u8> {
    let mut out = br#"{"type":"excalidraw","version":2,"elements":["#.to_vec();
    out.reserve(count * 3 + 4);
    for i in 0..count {
        out.extend_from_slice(if i > 0 { b",{}" } else { b"{}" });
    }
    out.extend_from_slice(b"]}");
    out
}

/// The scene embedded in an SVG Brulion wrote, as JSON.
fn embedded_scene(svg: &[u8]) -> Object {
    svg_payload(svg)
        .ok()
        .and_then(|scene| brulion_qtjson::parse(&scene).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// The text of the SVG's only <style> element ("" none), and how many there are.
fn style_sheet(svg: &[u8]) -> (String, usize) {
    let t = text(svg);
    let n = t.matches("<style").count();
    let css = match (t.find("<style>"), t.find("</style>")) {
        (Some(from), Some(to)) if to >= from => t[from + 7..to].to_owned(),
        _ => String::new(),
    };
    (css, n)
}

/// Time limits of the C++ (CPU milliseconds × BRULION_TEST_SLOWDOWN), more for a debug build.
fn time_limit_ms(ms: u128) -> u128 {
    let slowdown: u128 = std::env::var("BRULION_TEST_SLOWDOWN")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    ms * slowdown * if cfg!(debug_assertions) { 4 } else { 1 }
}

/// `QRectF::contains(QRectF)`.
fn rect_contains(a: &geom::Rect, b: &geom::Rect) -> bool {
    let span = |p: f64, l: f64| if l < 0.0 { (p + l, p) } else { (p, p + l) };
    let (l1, r1) = span(a.x, a.w);
    let (l2, r2) = span(b.x, b.w);
    if l1 == r1 || l2 == r2 || l2 < l1 || r2 > r1 {
        return false;
    }
    let (t1, b1) = span(a.y, a.h);
    let (t2, b2) = span(b.y, b.h);
    !(t1 == b1 || t2 == b2 || t2 < t1 || b2 > b1)
}

/// `QString::toInt()`: 0 for anything that is no whole number.
fn to_int(s: &str) -> i32 {
    s.trim().parse().unwrap_or(0)
}

// ---- checkSvg: what QXmlStreamReader tells of a document ----

/// The SVG's root element and whether the whole document is well-formed XML.
#[derive(Debug, Default)]
struct SvgCheck {
    well_formed: bool,
    /// The root's local name, its attributes (qualified name, value; namespace declarations are
    /// not attributes, as QXmlStreamReader reports them) and its namespace.
    root_name: String,
    root: Vec<(String, String)>,
    root_namespace: String,
    paths: usize,
    /// Every start element in order: its qualified name and its number of attributes.
    starts: Vec<(String, usize)>,
}

impl SvgCheck {
    fn root_value(&self, name: &str) -> &str {
        self.root
            .iter()
            .find(|(n, _)| n == name)
            .map_or("", |(_, v)| v.as_str())
    }

    fn root_int(&self, name: &str) -> i32 {
        to_int(self.root_value(name))
    }
}

/// A well-formedness check as QXmlStreamReader (with namespace processing) does it: the prolog
/// (XML declaration, comments, processing instructions, one DOCTYPE with its internal subset's
/// entities), one root element, nesting, attributes (quoted, no '<', each once), references
/// (predefined, numeric, declared — any with an external DTD), "]]>" not in text, declared
/// namespace prefixes, UTF-8 and XML characters.
fn check_svg(bytes: &[u8]) -> SvgCheck {
    let mut out = SvgCheck::default();
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let Ok(t) = std::str::from_utf8(bytes) else {
        return out;
    };
    let mut x = XmlCheck {
        s: t.as_bytes(),
        i: 0,
        entities: HashSet::new(),
        external_dtd: false,
        ns: Vec::new(),
    };
    out.well_formed = t.chars().all(is_xml_char) && x.document(&mut out).is_some();
    out
}

fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..)
}

fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\r' | b'\n')
}

fn is_name_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c == b':' || c >= 0x80
}

fn is_name_char(c: u8) -> bool {
    is_name_start(c) || c.is_ascii_digit() || c == b'-' || c == b'.'
}

fn split_qname(q: &str) -> Option<(&str, &str)> {
    match q.split_once(':') {
        None => Some(("", q)),
        Some((p, l)) if !p.is_empty() && !l.is_empty() && !l.contains(':') => Some((p, l)),
        _ => None,
    }
}

struct XmlCheck<'a> {
    s: &'a [u8],
    i: usize,
    entities: HashSet<String>,
    external_dtd: bool,
    ns: Vec<Vec<(String, String)>>,
}

impl XmlCheck<'_> {
    fn at(&self, p: &str) -> bool {
        self.s[self.i..].starts_with(p.as_bytes())
    }

    fn ws(&mut self) -> bool {
        let start = self.i;
        while self.i < self.s.len() && is_ws(self.s[self.i]) {
            self.i += 1;
        }
        self.i > start
    }

    fn skip_past(&mut self, end: &str) -> Option<()> {
        self.i = find(self.s, end.as_bytes(), self.i)? + end.len();
        Some(())
    }

    fn name(&mut self) -> Option<String> {
        let start = self.i;
        if !self.s.get(self.i).copied().is_some_and(is_name_start) {
            return None;
        }
        while self.s.get(self.i).copied().is_some_and(is_name_char) {
            self.i += 1;
        }
        Some(String::from_utf8_lossy(&self.s[start..self.i]).into_owned())
    }

    fn quoted(&mut self) -> Option<()> {
        let q = *self.s.get(self.i)?;
        if q != b'"' && q != b'\'' {
            return None;
        }
        self.i = find(self.s, &[q], self.i + 1)? + 1;
        Some(())
    }

    fn document(&mut self, out: &mut SvgCheck) -> Option<()> {
        if self.at("<?xml") && self.s.get(self.i + 5).copied().is_some_and(is_ws) {
            self.skip_past("?>")?;
        }
        let mut doctype = false;
        loop {
            self.ws();
            if self.i >= self.s.len() {
                return None; // no root element
            }
            if self.at("<!--") {
                self.comment()?;
            } else if self.at("<?") {
                self.pi()?;
            } else if self.at("<!DOCTYPE") && !doctype {
                doctype = true;
                self.doctype()?;
            } else if self.at("<") {
                break;
            } else {
                return None;
            }
        }
        self.element(out)?;
        loop {
            self.ws();
            if self.i >= self.s.len() {
                return Some(());
            }
            if self.at("<!--") {
                self.comment()?;
            } else if self.at("<?") {
                self.pi()?;
            } else {
                return None; // extra content at the end of the document
            }
        }
    }

    fn comment(&mut self) -> Option<()> {
        self.i += 4;
        self.skip_past("-->")
    }

    fn pi(&mut self) -> Option<()> {
        self.i += 2;
        let target = self.name()?;
        if target.eq_ignore_ascii_case("xml") {
            return None; // an XML declaration not at the start
        }
        if self.at("?>") {
            self.i += 2;
            return Some(());
        }
        if !self.ws() {
            return None;
        }
        self.skip_past("?>")
    }

    /// A markup declaration of the internal subset: up to its '>' outside quotes.
    fn declaration(&mut self) -> Option<()> {
        while self.i < self.s.len() {
            match self.s[self.i] {
                b'"' | b'\'' => self.quoted()?,
                b'>' => {
                    self.i += 1;
                    return Some(());
                }
                _ => self.i += 1,
            }
        }
        None
    }

    fn doctype(&mut self) -> Option<()> {
        self.i += 9;
        if !self.ws() {
            return None;
        }
        self.name()?;
        self.ws();
        if self.at("SYSTEM") {
            self.i += 6;
            self.ws();
            self.quoted()?;
            self.external_dtd = true;
            self.ws();
        } else if self.at("PUBLIC") {
            self.i += 6;
            self.ws();
            self.quoted()?;
            self.ws();
            self.quoted()?;
            self.external_dtd = true;
            self.ws();
        }
        if self.at("[") {
            self.i += 1;
            loop {
                self.ws();
                if self.at("]") {
                    self.i += 1;
                    break;
                } else if self.at("<!ENTITY") {
                    self.i += 8;
                    if !self.ws() {
                        return None;
                    }
                    let parameter = self.at("%");
                    if parameter {
                        self.i += 1;
                        self.ws();
                    }
                    let name = self.name()?;
                    self.declaration()?;
                    if !parameter {
                        self.entities.insert(name);
                    }
                } else if self.at("<!--") {
                    self.comment()?;
                } else if self.at("<?") {
                    self.pi()?;
                } else if self.at("<!") {
                    self.declaration()?;
                } else if self.at("%") {
                    self.i += 1;
                    self.name()?;
                    if !self.at(";") {
                        return None;
                    }
                    self.i += 1;
                } else {
                    return None;
                }
            }
            self.ws();
        }
        if !self.at(">") {
            return None;
        }
        self.i += 1;
        Some(())
    }

    fn element(&mut self, out: &mut SvgCheck) -> Option<()> {
        let mut stack: Vec<String> = Vec::new();
        self.start_tag(out, &mut stack)?;
        while !stack.is_empty() {
            if self.i >= self.s.len() {
                return None; // premature end of the document
            }
            if self.at("</") {
                self.i += 2;
                let name = self.name()?;
                self.ws();
                if !self.at(">") {
                    return None;
                }
                self.i += 1;
                if stack.pop()? != name {
                    return None;
                }
                self.ns.pop();
            } else if self.at("<!--") {
                self.comment()?;
            } else if self.at("<![CDATA[") {
                self.i += 9;
                self.skip_past("]]>")?;
            } else if self.at("<?") {
                self.pi()?;
            } else if self.at("<") {
                self.start_tag(out, &mut stack)?;
            } else {
                self.text()?;
            }
        }
        Some(())
    }

    fn text(&mut self) -> Option<()> {
        while self.i < self.s.len() && self.s[self.i] != b'<' {
            if self.s[self.i] == b'&' {
                self.reference()?;
            } else if self.at("]]>") {
                return None;
            } else {
                self.i += 1;
            }
        }
        Some(())
    }

    /// A reference at '&': its text when it is a predefined or a character one.
    fn reference(&mut self) -> Option<Option<char>> {
        self.i += 1;
        if self.at("#") {
            self.i += 1;
            let hex = self.at("x");
            if hex {
                self.i += 1;
            }
            let start = self.i;
            while self.s.get(self.i).is_some_and(|c| {
                if hex {
                    c.is_ascii_hexdigit()
                } else {
                    c.is_ascii_digit()
                }
            }) {
                self.i += 1;
            }
            let digits = std::str::from_utf8(&self.s[start..self.i]).ok()?;
            let v = u32::from_str_radix(digits, if hex { 16 } else { 10 }).ok()?;
            if !self.at(";") {
                return None;
            }
            self.i += 1;
            let c = char::from_u32(v)?;
            return is_xml_char(c).then_some(Some(c));
        }
        let name = self.name()?;
        if !self.at(";") {
            return None;
        }
        self.i += 1;
        let c = match name.as_str() {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ if self.entities.contains(&name) || self.external_dtd => return Some(None),
            _ => return None, // an entity not declared
        };
        Some(Some(c))
    }

    fn attribute_value(&mut self) -> Option<String> {
        let q = *self.s.get(self.i)?;
        if q != b'"' && q != b'\'' {
            return None;
        }
        self.i += 1;
        let mut v: Vec<u8> = Vec::new();
        loop {
            let c = *self.s.get(self.i)?;
            if c == q {
                self.i += 1;
                return String::from_utf8(v).ok();
            }
            if c == b'<' {
                return None;
            }
            if c == b'&' {
                let start = self.i;
                match self.reference()? {
                    Some(ch) => v.extend_from_slice(ch.to_string().as_bytes()),
                    None => v.extend_from_slice(&self.s[start..self.i]),
                }
            } else {
                v.push(if is_ws(c) { b' ' } else { c });
                self.i += 1;
            }
        }
    }

    fn resolve(&self, prefix: &str) -> Option<String> {
        if prefix == "xml" {
            return Some("http://www.w3.org/XML/1998/namespace".into());
        }
        for scope in self.ns.iter().rev() {
            if let Some((_, uri)) = scope.iter().rev().find(|(p, _)| p == prefix) {
                return Some(uri.clone());
            }
        }
        prefix.is_empty().then(String::new)
    }

    fn start_tag(&mut self, out: &mut SvgCheck, stack: &mut Vec<String>) -> Option<()> {
        self.i += 1;
        let qname = self.name()?;
        let mut attributes: Vec<(String, String)> = Vec::new();
        let mut declarations: Vec<(String, String)> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        let empty = loop {
            let spaced = self.ws();
            if self.at("/>") {
                self.i += 2;
                break true;
            }
            if self.at(">") {
                self.i += 1;
                break false;
            }
            if !spaced {
                return None;
            }
            let name = self.name()?;
            self.ws();
            if !self.at("=") {
                return None;
            }
            self.i += 1;
            self.ws();
            let value = self.attribute_value()?;
            if seen.contains(&name) {
                return None; // an attribute redefined
            }
            seen.push(name.clone());
            if name == "xmlns" {
                declarations.push((String::new(), value));
            } else if let Some(prefix) = name.strip_prefix("xmlns:") {
                declarations.push((prefix.to_owned(), value));
            } else {
                attributes.push((name, value));
            }
        };
        self.ns.push(declarations);
        let (prefix, local) = split_qname(&qname)?;
        let uri = self.resolve(prefix)?;
        for (a, _) in &attributes {
            let (p, _) = split_qname(a)?;
            if !p.is_empty() {
                self.resolve(p)?;
            }
        }
        if out.starts.is_empty() {
            out.root_name = local.to_owned();
            out.root = attributes.clone();
            out.root_namespace = uri;
        }
        if local == "path" {
            out.paths += 1;
        }
        out.starts.push((qname.clone(), attributes.len()));
        if empty {
            self.ns.pop();
        } else {
            stack.push(qname);
        }
        Some(())
    }
}

#[test]
fn check_svg_itself() {
    // (The checker the tests below rely on: what it takes and what it refuses.)
    let good: [&[u8]; 6] = [
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"5\"><path d=\"M0,0\"/></svg>",
        b"\xEF\xBB\xBF<?xml version=\"1.0\"?>\n<!-- \xc5\xbc -->\n<svg><![CDATA[<]]></svg>\n",
        b"<!DOCTYPE svg [<!ENTITY a \"b\">]><svg t=\"&a;&#x41;&lt;\">&a;</svg>",
        b"<!DOCTYPE svg PUBLIC \"-//x\" \"y.dtd\"><svg>&nieznana;</svg>",
        b"<s:svg xmlns:s=\"u\" xml:space=\"preserve\"><s:path/></s:svg>",
        b"<svg><?brulion x?></svg><!-- after -->",
    ];
    for g in good {
        assert!(check_svg(g).well_formed, "{}", text(g));
    }
    let bad: [&[u8]; 14] = [
        b"",
        b"<svg>",
        b"<svg></g>",
        b"<svg a=\"1\" a=\"2\"/>",
        b"<svg a=\"<\"/>",
        b"<svg a=\"1\"b=\"2\"/>",
        b"<svg>&nieznana;</svg>",
        b"<svg>]]></svg>",
        b"<svg/><svg/>",
        b"text<svg/>",
        b"<svg:svg/>",
        b"<svg>\x01</svg>",
        b"<svg>\xff</svg>",
        b"<svg><?xml version=\"1.0\"?></svg>",
    ];
    for b in bad {
        assert!(!check_svg(b).well_formed, "{}", text(b));
    }
    let c = check_svg(b"<s:svg xmlns:s=\"http://www.w3.org/2000/svg\" xmlns=\"d\" width=\"9\"><path/><s:path/></s:svg>");
    assert_eq!(c.root_name, "svg");
    assert_eq!(c.root_namespace, "http://www.w3.org/2000/svg");
    assert_eq!(c.root, vec![("width".to_owned(), "9".to_owned())]);
    assert_eq!(c.paths, 2);
}

// ---- the tests ----

#[test]
fn zlib_round_trip() {
    let t = "Zażółć gęślą jaźń — rysunek z wykładu "
        .repeat(200)
        .into_bytes();
    let z = deflate(&t);
    assert!(!z.is_empty());
    assert_eq!(z[0], 0x78); // a zlib stream, as pako writes
    assert!(z.len() < t.len());
    assert_eq!(inflate(&z, MAX_SCENE_BYTES), Some(t.clone()));
    // Broken, truncated, not compressed at all, too big.
    let mut broken = z.clone();
    broken[10] ^= 0x5a;
    broken[11] ^= 0x33;
    assert!(inflate(&broken, MAX_SCENE_BYTES).is_none());
    assert!(inflate(&z[..z.len() / 2], MAX_SCENE_BYTES).is_none());
    assert!(inflate(b"not zlib at all", MAX_SCENE_BYTES).is_none());
    assert!(inflate(b"", MAX_SCENE_BYTES).is_none());
    let zeros = vec![0u8; 4 * 1024 * 1024];
    assert!(inflate(&deflate(&zeros), 1024 * 1024).is_none()); // a "bomb" beyond the limit
    assert!(inflate(&deflate(&zeros), 8 * 1024 * 1024).is_some());
}

#[test]
fn payload_round_trip() {
    let d = Drawing {
        strokes: vec![
            wavy_stroke("a", 0.0, 0.0, 20, false),
            wavy_stroke("b", 10.0, 40.0, 30, true),
        ],
        ..Default::default()
    };
    let scene = scene_json(&d);
    let b = encode_payload(&scene);
    assert!(!b.contains(&b'\n'));
    assert_eq!(decode_payload(&b, 2), Some(scene.clone()));
    // Whitespace and CRLF between the markers.
    let wrapped = cat(&[b"\r\n  ", &b[..40], b"\r\n", &b[40..], b"\n\t"]);
    assert_eq!(decode_payload(&wrapped, 2), Some(scene));
    // Not base64, truncated base64, empty.
    assert!(decode_payload(b"@@@@not*base64", 2).is_none());
    assert!(decode_payload(&b[..b.len() / 2], 2).is_none());
    assert!(decode_payload(b"", 2).is_none());
    // Base64 of JSON that is no payload.
    assert!(decode_payload(&b64(br#"{"hello":"world"}"#), 2).is_none());
    assert!(decode_payload(&b64(b"[1,2,3]"), 2).is_none());
    assert!(decode_payload(&b64(br#"{"encoded":"x","encoding":"other"}"#), 2).is_none());
}

#[test]
fn uncompressed_payload() {
    // compressed:false keeps the UTF-8 scene as a byte string ("ą" = two characters).
    let scene = r#"{"type":"excalidraw","version":2,"source":"Zażółć","elements":[]}"#;
    let wrapper = format!(
        r#"{{"version":"1","encoding":"bstring","compressed":false,"encoded":"{}"}}"#,
        scene.replace('"', "\\\"")
    );
    let decoded = decode_payload(&b64(wrapper.as_bytes()), 2);
    assert_eq!(decoded.as_deref(), Some(scene.as_bytes()));
    let d = parse_scene(&decoded.unwrap_or_default());
    assert!(d.is_some());
    assert_eq!(
        d.map(|d| d.scene.value("source").to_qstring()).as_deref(),
        Some("Zażółć")
    );
}

#[test]
fn svg_payloads() {
    let b = encode_payload(&scene_json(&Drawing::default()));
    let h: &[u8] =
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><!-- payload-type:application/vnd.excalidraw+json -->";
    let rows: Vec<(&str, Vec<u8>, bool, bool)> = vec![
        (
            "plain svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect/></svg>".to_vec(),
            false,
            false,
        ),
        ("png", b"\x89PNG\r\n\x1a\n....".to_vec(), false, false),
        (
            "ok",
            cat(&[
                h,
                b"<!-- payload-version:2 --><!-- payload-start -->",
                &b,
                b"<!-- payload-end --></svg>",
            ]),
            true,
            false,
        ),
        (
            "crlf around",
            cat(&[
                h,
                b"<!-- payload-version:2 -->\r\n<!-- payload-start -->\r\n  ",
                &b,
                b"\r\n<!-- payload-end -->\r\n</svg>",
            ]),
            true,
            false,
        ),
        (
            "no end marker",
            cat(&[
                h,
                b"<!-- payload-version:2 --><!-- payload-start -->",
                &b,
                b"</svg>",
            ]),
            false,
            true,
        ),
        (
            "no start marker",
            cat(&[
                h,
                b"<!-- payload-version:2 -->",
                &b,
                b"<!-- payload-end -->",
            ]),
            false,
            true,
        ),
        (
            "truncated base64",
            cat(&[
                h,
                b"<!-- payload-version:2 --><!-- payload-start -->",
                &b[..b.len() - 9],
                b"<!-- payload-end -->",
            ]),
            false,
            true,
        ),
        (
            "wrong json",
            cat(&[
                h,
                b"<!-- payload-version:2 --><!-- payload-start -->",
                &b64(b"{not json"),
                b"<!-- payload-end -->",
            ]),
            false,
            true,
        ),
        (
            "huge version number",
            cat(&[
                h,
                b"<!-- payload-version:99999999999 --><!-- payload-start -->",
                &b,
                b"<!-- payload-end -->",
            ]),
            true,
            false,
        ),
    ];
    for (name, svg, found, corrupt) in rows {
        let payload = svg_payload(&svg);
        assert_eq!(payload.is_ok(), found, "{name}");
        assert_eq!(payload == Err(ReadError::Corrupt), corrupt, "{name}");
        let read = read_drawing(&svg);
        assert_eq!(read.is_ok(), found, "{name}");
        let expected = if corrupt {
            ReadError::Corrupt
        } else {
            ReadError::NoScene
        };
        assert_eq!(
            read.err().unwrap_or_default(),
            if found { ReadError::None } else { expected },
            "{name}"
        );
    }
}

#[test]
fn fixtures() {
    // (Text, shapes and pictures are elements Brulion draws and edits; a frame is not.)
    let rows = [
        (
            "excalidraw.com v2 (text)",
            "smiley_embedded_v2.svg",
            1,
            0,
            "#ffffff",
        ),
        (
            "excalidraw.com v1 (text)",
            "test_embedded_v1.svg",
            1,
            0,
            "#ffffff",
        ),
        ("freehand only", "excalidraw_freedraw.svg", 2, 0, "#ffffff"),
        (
            "freehand, uncompressed",
            "excalidraw_freedraw_uncompressed.svg",
            2,
            0,
            "#ffffff",
        ),
        ("mixed svg", "excalidraw_mixed.svg", 3, 0, "#ffffff"),
        (
            "mixed .excalidraw",
            "excalidraw_mixed.excalidraw",
            3,
            0,
            "#ffffff",
        ),
        ("shapes svg", "excalidraw_shapes.svg", 16, 0, "#ffffff"),
        (
            "shapes .excalidraw",
            "excalidraw_shapes.excalidraw",
            16,
            0,
            "#ffffff",
        ),
        ("a frame", "excalidraw_frame.svg", 1, 1, "#ffffff"),
    ];
    for (name, file, strokes, foreign, paper) in rows {
        let bytes = fixture(file);
        let d = read_drawing(&bytes);
        assert!(d.is_ok(), "{name}: {d:?}");
        let Ok(d) = d else { continue };
        assert_eq!(d.strokes.len(), strokes, "{name}");
        assert_eq!(d.foreign.len(), foreign, "{name}");
        assert_eq!(editable(&d), foreign == 0, "{name}");
        assert_eq!(d.paper, paper, "{name}");
        if file.ends_with(".svg") {
            assert!(looks_like_excalidraw_svg(head(&bytes)), "{name}");
        }
    }
}

#[test]
fn freehand_fixture_values() {
    let d = read_drawing(&fixture("excalidraw_freedraw.svg")).expect("a drawing");
    // The deleted stroke is gone; the others are in scene coordinates.
    let a = &d.strokes[0];
    assert_eq!(a.id, "Qk8_3vL1nYbXc0Rr2mT9a");
    assert_eq!(a.points.len(), 24);
    assert_eq!(
        a.points[0],
        StrokePoint {
            x: 412.5,
            y: 230.25,
            pressure: 0.2
        }
    );
    assert_eq!(a.points[1].x, 412.5 + 5.25);
    assert!(!a.simulate_pressure);
    assert_eq!(a.width, 2.0);
    assert_eq!(a.color, "#1e1e1e");
    let b = &d.strokes[1];
    assert!(b.simulate_pressure);
    assert_eq!(b.opacity, 80);
    assert_eq!(b.color, "#e03131");
    assert_eq!(b.points[3].pressure, 0.5);
    assert_eq!(d.app_state.value("gridSize").to_int(), 20);
}

#[test]
fn unknown_fields_survive() {
    // Read, written, read again: every element as it was (index, customData, frameId …), the
    // appState's other keys, the scene's source.
    let d = read_drawing(&fixture("excalidraw_mixed.svg")).expect("a drawing");
    let json = scene_json(&d);
    let again = parse_scene(&json).expect("the scene again");
    assert_eq!(again.strokes.len(), d.strokes.len());
    assert!(object_eq(&again.strokes[0].element, &d.strokes[0].element));
    assert_eq!(again.strokes[0].element.value("index").to_qstring(), "a0");
    for (i, (x, y)) in again.strokes.iter().zip(&d.strokes).enumerate() {
        assert!(object_eq(&x.element, &y.element), "element {i}");
    }
    assert_eq!(
        again.strokes[2].element.value("text").to_qstring(),
        "Zażółć gęślą jaźń"
    );
    assert_eq!(again.strokes[2].text, "Zażółć gęślą jaźń");
    assert_eq!(again.strokes[1].element.value("index").to_qstring(), "a1");
    assert_eq!(again.app_state.value("gridStep").to_int(), 5);
    assert_eq!(
        again.scene.value("source").to_qstring(),
        "https://excalidraw.com"
    );
    assert_eq!(scene_json(&again), json);
    // Through Brulion's SVG too.
    let via_svg = read_drawing(&svg_of(&d)).expect("Brulion's SVG");
    assert_eq!(via_svg.strokes.len(), d.strokes.len());
    assert!(object_eq(
        &via_svg.strokes[1].element,
        &d.strokes[1].element
    ));
    assert!(object_eq(
        &via_svg.strokes[0].element,
        &d.strokes[0].element
    ));
    let freehand = read_drawing(&fixture("excalidraw_freedraw.svg")).expect("freehand");
    let back = read_drawing(&svg_of(&freehand)).expect("freehand again");
    assert_eq!(
        back.strokes[1]
            .element
            .value("customData")
            .get("note")
            .to_qstring(),
        "kept"
    );
}

#[test]
fn foreign_elements() {
    // `stroke`: an element Brulion draws and edits (else foreign: the drawing is read-only).
    let rows: [(&str, &str, bool); 23] = [
        (
            "freedraw",
            r#"{"type":"freedraw","x":1,"y":2,"points":[[0,0],[3,4]]}"#,
            true,
        ),
        (
            "rotated",
            r#"{"type":"freedraw","x":1,"y":2,"angle":0.5,"points":[[0,0],[3,4]]}"#,
            true,
        ),
        (
            "filled",
            r##"{"type":"freedraw","x":1,"y":2,"backgroundColor":"#ffc9c9","points":[[0,0]]}"##,
            true,
        ),
        (
            "angle of text",
            r#"{"type":"freedraw","x":1,"y":2,"angle":"pół","points":[[0,0],[3,4]]}"#,
            false,
        ),
        (
            "no points",
            r#"{"type":"freedraw","x":1,"y":2,"points":[]}"#,
            false,
        ),
        (
            "point of text",
            r#"{"type":"freedraw","x":1,"y":2,"points":[["a","b"]]}"#,
            false,
        ),
        (
            "short point",
            r#"{"type":"freedraw","x":1,"y":2,"points":[[1]]}"#,
            false,
        ),
        (
            "no x",
            r#"{"type":"freedraw","y":2,"points":[[0,0]]}"#,
            false,
        ),
        (
            "bad pressure",
            r#"{"type":"freedraw","x":1,"y":2,"simulatePressure":false,"pressures":["x"],"points":[[0,0]]}"#,
            false,
        ),
        (
            "pressures of another length",
            r#"{"type":"freedraw","x":1,"y":2,"simulatePressure":false,"pressures":[0.3],"points":[[0,0],[1,1]]}"#,
            true,
        ),
        // Far away (CoordinateLimit): shown, never edited — the paper's lines stay bounded.
        (
            "far away",
            r#"{"type":"freedraw","x":1e18,"y":1e18,"points":[[0,0],[1024,1024]]}"#,
            false,
        ),
        (
            "a point far away",
            r#"{"type":"freedraw","x":0,"y":0,"points":[[0,0],[0,1000001]]}"#,
            false,
        ),
        (
            "at the limit",
            r#"{"type":"freedraw","x":-1e6,"y":0,"points":[[0,0],[2e6,1e6]]}"#,
            true,
        ),
        (
            "rectangle",
            r#"{"type":"rectangle","x":1,"y":2,"width":3,"height":4}"#,
            true,
        ),
        (
            "image",
            r#"{"type":"image","x":1,"y":2,"fileId":"abc"}"#,
            true,
        ),
        (
            "text",
            r#"{"type":"text","x":1,"y":2,"text":"źdźbło"}"#,
            true,
        ),
        (
            "frame",
            r#"{"type":"frame","x":1,"y":2,"width":3,"height":4}"#,
            false,
        ),
        ("magic frame", r#"{"type":"magicframe","x":1,"y":2}"#, false),
        (
            "embedded page",
            r#"{"type":"embeddable","x":1,"y":2,"link":"x"}"#,
            false,
        ),
        ("iframe", r#"{"type":"iframe","x":1,"y":2}"#, false),
        (
            "a kind of the future",
            r#"{"type":"kółko","x":1,"y":2}"#,
            false,
        ),
        (
            "rectangle far away",
            r#"{"type":"rectangle","x":0,"y":0,"width":2e6,"height":4}"#,
            false,
        ),
        ("not an object", "42", false),
    ];
    for (name, element, stroke) in rows {
        let scene = format!(r#"{{"type":"excalidraw","version":2,"elements":[{element}]}}"#);
        let d = parse_scene(scene.as_bytes());
        assert!(d.is_some(), "{name}");
        let Some(d) = d else { continue };
        assert_eq!(d.strokes.len(), usize::from(stroke), "{name}");
        assert_eq!(d.foreign.len(), usize::from(!stroke), "{name}");
        assert_eq!(editable(&d), stroke, "{name}");
        if stroke {
            assert!(d.strokes[0].simulate_pressure, "{name}"); // no matching pressures: simulated
        }
    }
}

#[test]
fn not_a_scene() {
    let rows: [(&str, &[u8]); 6] = [
        ("empty", b""),
        ("text", "Zażółć gęślą jaźń".as_bytes()),
        ("json array", b"[1,2]"),
        (
            "other json",
            br#"{"type":"excalidrawlib","libraryItems":[]}"#,
        ),
        (
            "elements not array",
            br#"{"type":"excalidraw","elements":{}}"#,
        ),
        ("broken json", br#"{"type":"excalidraw","#),
    ];
    for (name, bytes) in rows {
        assert_eq!(
            read_drawing(bytes).err(),
            Some(ReadError::NoScene),
            "{name}"
        );
    }
}

#[test]
fn excalidraw_file_with_bom() {
    let bytes = cat(&[b"\xEF\xBB\xBF\r\n", &fixture("excalidraw_mixed.excalidraw")]);
    let d = read_drawing(&bytes).expect("a drawing");
    assert_eq!(d.strokes.len(), 3);
}

#[test]
fn head_check() {
    let d = Drawing {
        strokes: vec![wavy_stroke("x", 0.0, 0.0, 5, false)],
        ..Default::default()
    };
    let ours = svg_of(&d);
    let late = cat(&[
        b"<svg>",
        &vec![b' '; HEAD_BYTES],
        b"<!-- payload-type:application/vnd.excalidraw+json --></svg>",
    ]);
    let rows: [(&str, Vec<u8>, bool); 5] = [
        (
            "plain svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><path d=\"M0,0\"/></svg>".to_vec(),
            false,
        ),
        (
            "excalidraw export without the scene",
            b"<svg><!-- svg-source:excalidraw --><metadata></metadata></svg>".to_vec(),
            false,
        ),
        ("ours", head(&ours).to_vec(), true),
        ("bom", cat(&[b"\xEF\xBB\xBF", head(&ours)]), true),
        ("marker after the head", head(&late).to_vec(), false),
    ];
    for (name, h, drawing) in rows {
        assert_eq!(looks_like_excalidraw_svg(&h), drawing, "{name}");
    }
}

#[test]
fn new_stroke_element() {
    let mut s = wavy_stroke("Rysunek-ćw-3", 100.123, 50.456, 4, true);
    s.color = "#2f6fdd".into();
    s.width = 0.5;
    let e = stroke_element(&s);
    assert_eq!(e.value("type").to_qstring(), "freedraw");
    assert_eq!(e.value("id").to_qstring(), "Rysunek-ćw-3");
    assert_eq!(e.value("x").to_double(), 100.12);
    assert_eq!(e.value("y").to_double(), 50.46);
    let points = e.value("points").as_array().cloned().unwrap_or_default();
    assert_eq!(points.len(), 4);
    assert!(array_eq(
        points[0].as_array().map_or(&[][..], Vec::as_slice),
        &[Value::Integer(0), Value::Integer(0)]
    ));
    assert_eq!(points[1].at(0).to_double(), 4.0);
    assert_eq!(e.value("pressures").as_array().map_or(0, Vec::len), 4);
    assert!(!e.value("simulatePressure").to_bool());
    assert_eq!(e.value("strokeWidth").to_double(), 0.5);
    assert!(!e.value("isDeleted").to_bool());
    assert_eq!(e.value("updated").to_double(), 1761568000000.0);
    assert!(!e.contains_key("customData"));
    assert!(e.value("width").to_double() > 11.0);
    s.tool = Tool::Highlighter;
    s.simulate_pressure = true;
    let h = stroke_element(&s);
    assert_eq!(
        h.value("customData").get("brulionTool").to_qstring(),
        "highlighter"
    );
    assert!(h.value("pressures").as_array().is_none_or(Vec::is_empty));
    // Read back.
    let d = Drawing {
        strokes: vec![s],
        ..Default::default()
    };
    let back = parse_scene(&scene_json(&d)).expect("read back");
    assert_eq!(back.strokes[0].tool, Tool::Highlighter);
    assert_eq!(back.strokes[0].color, "#2f6fdd");
}

#[test]
fn svg_of_drawing() {
    let rows = [
        ("empty, plain", Background::Plain, 0),
        ("empty, lines", Background::Lines, 0),
        ("one stroke", Background::Plain, 1),
        ("lines", Background::Lines, 3),
        ("grid", Background::Grid, 3),
        ("many", Background::Grid, 200),
    ];
    for (name, background, strokes) in rows {
        let mut d = Drawing {
            background,
            ..Default::default()
        };
        for i in 0..strokes {
            d.strokes.push(wavy_stroke(
                &format!("s{i}"),
                f64::from(-40 + (i % 10) * 30),
                f64::from(20 + (i / 10) * 25),
                15,
                i % 2 != 0,
            ));
        }
        if strokes > 1 {
            d.strokes[1].tool = Tool::Highlighter;
            d.strokes[1].opacity = 35;
            d.strokes[1].width = 4.0;
            d.strokes[1].color = "#ffd43b".into();
        }
        let svg = svg_of(&d);
        let check = check_svg(&svg);
        assert!(check.well_formed, "{name}");
        assert_eq!(check.root_name, "svg", "{name}");
        assert_eq!(check.root_namespace, "http://www.w3.org/2000/svg", "{name}");
        let w = check.root_int("width");
        let h = check.root_int("height");
        assert_eq!(
            check.root_value("viewBox"),
            format!("0 0 {w} {h}"),
            "{name}"
        );
        if strokes == 0 {
            assert_eq!(w, EMPTY_WIDTH, "{name}");
            assert_eq!(h, EMPTY_HEIGHT, "{name}");
        } else {
            let b = bounds(&d);
            assert!(
                (f64::from(w) - (b.width() + 2.0 * SVG_MARGIN)).abs() <= 2.0,
                "{name}"
            );
            assert!(
                (f64::from(h) - (b.height() + 2.0 * SVG_MARGIN)).abs() <= 2.0,
                "{name}"
            );
        }
        let rules = usize::from(d.background != Background::Plain);
        assert_eq!(check.paths, strokes as usize + rules, "{name}");
        assert!(contains(&svg, "<rect x=\"0\" y=\"0\""), "{name}");
        assert!(contains(&svg, "<!-- svg-source:excalidraw -->"), "{name}");
        assert!(looks_like_excalidraw_svg(head(&svg)), "{name}");
        assert_eq!(
            contains(&svg, "fill-opacity=\"0.35\""),
            strokes > 1,
            "{name}"
        );
        // The payload is one line between the markers (excalidraw.com's pattern takes no newline).
        let start = find(&svg, b"<!-- payload-start -->", 0).unwrap_or(0);
        let end = find(&svg, b"<!-- payload-end -->", 0).unwrap_or(0);
        assert!(start > 0 && end > start, "{name}");
        assert!(!svg[start..end].contains(&b'\n'), "{name}");
        // Read back as the same drawing.
        let back = read_drawing(&svg).expect("read back");
        assert_eq!(back.background, d.background, "{name}");
        assert_eq!(back.strokes.len(), d.strokes.len(), "{name}");
        for (x, y) in back.strokes.iter().zip(&d.strokes) {
            assert_eq!(x.id, y.id, "{name}");
            assert_eq!(x.points.len(), y.points.len(), "{name}");
            let (Some(px), Some(py)) = (x.points.last(), y.points.last()) else {
                panic!("{name}: no points");
            };
            assert!((px.x - py.x).abs() < 0.01, "{name}");
        }
        // Written again from what was read: the same file.
        assert_eq!(svg_of(&back), svg, "{name}");
    }
}

#[test]
fn svg_of_huge_drawing_is_bounded() {
    let rows = [
        ("the limit, lines", COORDINATE_LIMIT, Background::Lines),
        ("the limit, grid", COORDINATE_LIMIT, Background::Grid),
        // Beyond what is read or drawn (a caller's own drawing): no endless loop, no huge file.
        ("1e9, lines", 1e9, Background::Lines),
        ("1e18, grid", 1e18, Background::Grid),
    ];
    for (name, far, background) in rows {
        let mut d = Drawing {
            background,
            ..Default::default()
        };
        d.strokes.push(wavy_stroke("źdźbło", -far, -far, 5, false));
        d.strokes
            .push(wavy_stroke("ćma", far - 100.0, far - 100.0, 5, false));
        let timer = Instant::now();
        let svg = svg_of(&d);
        let ms = timer.elapsed().as_millis();
        assert!(ms < time_limit_ms(5000), "{name}: {ms} ms");
        assert!(svg.len() < 16 * 1024 * 1024, "{name}: {}", svg.len());
        let check = check_svg(&svg);
        assert!(check.well_formed, "{name}");
        assert!(check.root_int("width") >= 1, "{name}");
        // At the limit every line is there (2e6 / 32 of them, in one path).
        if far == COORDINATE_LIMIT {
            assert!(
                count(&svg, b"H") >= (2.0 * COORDINATE_LIMIT / LINE_SPACING) as usize,
                "{name}"
            );
        }
    }
}

#[test]
fn svg_colours_are_safe() {
    let rows = [
        ("hex", "#1F2430", "#1f2430"),
        ("short hex", "#abc", "#abc"),
        ("with alpha", "#11223344", "#11223344"),
        ("markup", "\"/><script>alert(1)</script>", "#1e1e1e"),
        ("named", "red", "#1e1e1e"),
        ("bad digit", "#12345g", "#1e1e1e"),
        ("polish", "#ąęćżźń", "#1e1e1e"),
    ];
    for (name, color, written) in rows {
        assert_eq!(safe_color(color, "#1e1e1e"), written, "{name}");
        let mut d = Drawing {
            paper: color.into(),
            strokes: vec![wavy_stroke("x", 0.0, 0.0, 6, false)],
            ..Default::default()
        };
        d.strokes[0].color = color.into();
        let svg = svg_of(&d);
        assert!(check_svg(&svg).well_formed, "{name}");
        assert!(!contains(&svg, "<script"), "{name}");
    }
}

#[test]
fn bounds_cover_outlines() {
    let mut d = Drawing::default();
    assert!(bounds(&d).is_null());
    d.strokes = vec![
        wavy_stroke("a", 0.0, 0.0, 10, false),
        wavy_stroke("b", 200.0, 300.0, 10, false),
    ];
    let b = bounds(&d);
    // (The outline reaches beyond the points by the pen's radius.)
    assert!(b.left() < 0.0 && b.top() < 0.0, "{b:?}");
    assert!(b.right() > 236.0 && b.bottom() > 312.0, "{b:?}");
    let empty = Element::default();
    assert!(stroke_bounds(&empty).is_null());
    d.strokes.push(empty);
    assert_eq!(bounds(&d), b);
}

#[test]
fn hostile_scenes_are_refused_early() {
    // A small file synced or imported into the notebook (an SVG with an embedded scene) that
    // would inflate and parse into gigabytes is refused before it is parsed.
    let mut padded = br#"{"type":"excalidraw","version":2,"elements":[],"source":""#.to_vec();
    padded.extend(std::iter::repeat_n(b'a', 40 * 1024 * 1024));
    padded.extend_from_slice(b"\"}");
    let rows: [(&str, Vec<u8>, bool); 4] = [
        (
            "a long stroke, within the budget",
            freedraw_scene(100_000),
            true,
        ),
        (
            "one stroke of a million points",
            freedraw_scene(1_000_000),
            false,
        ),
        (
            "six hundred thousand empty elements",
            empty_elements_scene(600_000),
            false,
        ),
        // Beyond MaxSceneBytes: a few KB of zlib inflating to 40 MB.
        ("inflating beyond the scene limit", padded, false),
    ];
    for (name, scene, readable) in rows {
        let svg = cat(&[
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><!-- svg-source:excalidraw -->\
              <!-- payload-type:application/vnd.excalidraw+json --><!-- payload-version:2 -->\
              <!-- payload-start -->",
            &encode_payload(&scene),
            b"<!-- payload-end --></svg>",
        ]);
        assert!(svg.len() < 2 * 1024 * 1024, "{name}");
        let timer = Instant::now();
        let d = read_drawing(&svg);
        let ms = timer.elapsed().as_millis();
        assert_eq!(d.is_ok(), readable, "{name}");
        match d {
            Ok(d) => assert_eq!(d.strokes.len(), 1, "{name}"),
            Err(e) => assert_eq!(e, ReadError::Corrupt, "{name}"),
        }
        assert!(ms < time_limit_ms(5000), "{name}: {ms} ms");
    }
}

#[test]
fn custom_paper_in_the_file() {
    let cream = "#fff9db";
    let rows = [
        (
            "light",
            PaperTheme::Light,
            display_paper(cream, false),
            String::new(),
        ),
        (
            "dark",
            PaperTheme::Dark,
            display_paper(cream, true),
            String::new(),
        ),
        (
            "auto",
            PaperTheme::Auto,
            display_paper(cream, false),
            format!(
                ".p{{fill:{}}}.r{{stroke:{}}}",
                display_paper(cream, true),
                display_rule(true, cream)
            ),
        ),
    ];
    for (name, theme, rect, css) in rows {
        let d = Drawing {
            paper: cream.into(),
            background: Background::Lines,
            theme,
            ..Default::default()
        };
        let svg = svg_of(&d);
        let t = text(&svg);
        assert!(t.contains(&format!("fill=\"{rect}\"")), "{name}: {t}");
        let shown_dark = d.theme == PaperTheme::Dark;
        assert!(
            t.contains(&format!(
                "stroke=\"{}\"",
                display_rule(shown_dark, &d.paper)
            )),
            "{name}: {t}"
        );
        if !css.is_empty() {
            assert!(t.contains(&css), "{name}: {t}");
        }
        // The colour stays as drawn, whatever the theme.
        let back = read_drawing(&svg).expect("read back");
        assert_eq!(back.paper, cream, "{name}");
    }
}

#[test]
fn paper_theme_round_trip() {
    let rows: [(&str, &str, PaperTheme); 10] = [
        ("none", "{}", PaperTheme::Auto),
        ("light", r#"{"brulionTheme":"light"}"#, PaperTheme::Light),
        ("dark", r#"{"brulionTheme":"dark"}"#, PaperTheme::Dark),
        ("auto", r#"{"brulionTheme":"auto"}"#, PaperTheme::Auto),
        ("unknown", r#"{"brulionTheme":"sepia"}"#, PaperTheme::Auto),
        ("upper case", r#"{"brulionTheme":"DARK"}"#, PaperTheme::Auto),
        ("number", r#"{"brulionTheme":42}"#, PaperTheme::Auto),
        ("null", r#"{"brulionTheme":null}"#, PaperTheme::Auto),
        (
            "object",
            r#"{"brulionTheme":{"ciemny":true}}"#,
            PaperTheme::Auto,
        ),
        (
            "with others",
            r#"{"gridSize":20,"brulionBackground":"grid","zażółć":1,"brulionTheme":"dark","theme":"light"}"#,
            PaperTheme::Dark,
        ),
    ];
    for (name, app_state, theme) in rows {
        let scene =
            format!(r#"{{"type":"excalidraw","version":2,"elements":[],"appState":{app_state}}}"#);
        let mut d = parse_scene(scene.as_bytes()).expect("a scene");
        assert_eq!(d.theme, theme, "{name}");
        assert_eq!(
            paper_theme_from_name(paper_theme_name(d.theme)),
            d.theme,
            "{name}"
        );
        // Written back: the key only for Light and Dark; every other key as it was.
        let before = brulion_qtjson::parse(app_state.as_bytes())
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        for t in [PaperTheme::Auto, PaperTheme::Light, PaperTheme::Dark] {
            d.theme = t;
            let written = brulion_qtjson::parse(&scene_json(&d))
                .ok()
                .and_then(|v| v.get("appState").as_object().cloned())
                .unwrap_or_default();
            if t == PaperTheme::Auto {
                assert!(!written.contains_key("brulionTheme"), "{name}");
            } else {
                assert_eq!(
                    written.value("brulionTheme").to_qstring(),
                    paper_theme_name(t),
                    "{name}"
                );
            }
            for (key, value) in before.iter() {
                if key.as_str() != "brulionTheme" {
                    assert!(
                        value_eq(written.value(key.as_str()), value),
                        "{name}: {}",
                        key.as_str()
                    );
                }
            }
            let back = parse_scene(&scene_json(&d)).expect("read back");
            assert_eq!(back.theme, t, "{name}");
            assert_eq!(back.background, d.background, "{name}");
        }
    }
}

/// The names `class="…"` uses, and the ones `.…{` defines (the C++'s two regular expressions).
fn names_after(t: &str, open: &str, close: char) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut rest = t;
    while let Some(at) = rest.find(open) {
        let after = &rest[at + open.len()..];
        let len = after
            .find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
            .unwrap_or(after.len());
        if len > 0 && after[len..].starts_with(close) {
            out.insert(after[..len].to_owned());
            rest = &after[len + 1..];
        } else {
            rest = &rest[at + 1..];
        }
    }
    out
}

#[test]
fn svg_themes() {
    let rows = [
        ("light", PaperTheme::Light, "#1f2430"),
        ("dark", PaperTheme::Dark, "#1f2430"),
        ("auto", PaperTheme::Auto, "#1f2430"),
        // A scene from anywhere: the colour is no markup in the attributes nor in the CSS.
        (
            "auto, hostile colour",
            PaperTheme::Auto,
            "#123;}</style><script>",
        ),
        ("dark, hostile colour", PaperTheme::Dark, "#fff\"/><script>"),
        ("auto, short form", PaperTheme::Auto, "#E03"),
    ];
    for (name, theme, ink_color) in rows {
        let mut d = two_strokes();
        d.theme = theme;
        d.strokes[0].color = ink_color.into();
        d.strokes
            .push(wavy_stroke("druga linia ćwiczenia", 30.0, 90.0, 10, false));
        d.strokes
            .push(wavy_stroke("niebieska", 30.0, 120.0, 10, false));
        if let Some(last) = d.strokes.last_mut() {
            last.color = "#2f6fdd".into();
        }
        let svg = svg_of(&d);
        let check = check_svg(&svg);
        assert!(check.well_formed, "{name}");
        assert_eq!(check.paths, 5, "{name}");
        assert!(!contains(&svg, "<script"), "{name}");
        assert!(looks_like_excalidraw_svg(head(&svg)), "{name}");
        // The scene keeps the colours as drawn, and the choice.
        let scene = embedded_scene(&svg);
        assert_eq!(
            scene
                .value("elements")
                .at(0)
                .get("strokeColor")
                .to_qstring(),
            ink_color,
            "{name}"
        );
        assert_eq!(
            scene.value("appState").get("brulionTheme").to_qstring(),
            if d.theme == PaperTheme::Auto {
                ""
            } else {
                paper_theme_name(d.theme)
            },
            "{name}"
        );
        let back = read_drawing(&svg).expect("read back");
        assert_eq!(back.theme, d.theme, "{name}");
        assert_eq!(svg_of(&back), svg, "{name}");
        let (css, styles) = style_sheet(&svg);
        let ink = safe_color(ink_color, "#1e1e1e");
        match d.theme {
            PaperTheme::Light => {
                assert_eq!(styles, 0, "{name}");
                assert!(!contains(&svg, "class="), "{name}");
                assert!(contains(&svg, "fill=\"#ffffff\""), "{name}");
                assert!(contains(&svg, format!("fill=\"{ink}\"")), "{name}");
                assert!(contains(&svg, "stroke=\"#c9d3e0\""), "{name}");
                assert!(
                    contains(&svg, "fill=\"#ffd43b\" fill-opacity=\"0.4\""),
                    "{name}"
                );
            }
            PaperTheme::Dark => {
                // The dark picture in the attributes: every program shows it dark.
                assert_eq!(styles, 0, "{name}");
                assert!(!contains(&svg, "class="), "{name}");
                assert!(contains(&svg, "<rect x=\"0\" y=\"0\""), "{name}");
                assert!(contains(&svg, "fill=\"#121212\""), "{name}");
                assert!(!contains(&svg, "fill=\"#ffffff\""), "{name}");
                assert!(
                    contains(&svg, format!("fill=\"{}\"", dark_color(&ink, ""))),
                    "{name}"
                );
                assert!(contains(&svg, "fill=\"#6198f7\""), "{name}");
                assert!(contains(&svg, "stroke=\"#323a45\""), "{name}");
                assert!(
                    contains(&svg, "fill=\"#ffd43b\" fill-opacity=\"0.5\""),
                    "{name}"
                );
            }
            PaperTheme::Auto => {
                // The light picture, and the dark one for browsers in one @media block right
                // after the metadata.
                assert_eq!(styles, 1, "{name}");
                assert!(
                    contains(
                        &svg,
                        "</metadata>\n<style>@media (prefers-color-scheme: dark){"
                    ),
                    "{name}"
                );
                assert!(contains(&svg, "fill=\"#ffffff\" class=\"p\""), "{name}");
                assert!(
                    contains(&svg, format!("fill=\"{ink}\" class=\"k0\"")),
                    "{name}"
                );
                assert!(
                    contains(&svg, "fill=\"#ffd43b\" fill-opacity=\"0.4\" class=\"h0\""),
                    "{name}"
                );
                // One class per pen colour: the second stroke's #1f2430 shares the first one's
                // unless that one has another colour.
                let shared = ink == "#1f2430";
                let k = if shared { "k1" } else { "k2" };
                assert!(
                    contains(&svg, format!("fill=\"#2f6fdd\" class=\"{k}\"")),
                    "{name}"
                );
                // ^@media \(prefers-color-scheme: dark\)\{[@#.a-z0-9{}:;()\- ]*\}$
                let shape = css
                    .strip_prefix("@media (prefers-color-scheme: dark){")
                    .and_then(|r| r.strip_suffix('}'))
                    .is_some_and(|mid| {
                        mid.chars().all(|c| {
                            c.is_ascii_lowercase()
                                || c.is_ascii_digit()
                                || "@#.{}:;()- ".contains(c)
                        })
                    });
                assert!(shape, "{name}: {css}");
                assert!(css.contains(".p{fill:#121212}"), "{name}");
                assert!(css.contains(".r{stroke:#323a45}"), "{name}");
                assert!(
                    css.contains(&format!(".k0{{fill:{}}}", dark_color(&ink, ""))),
                    "{name}"
                );
                assert!(css.contains(".h0{fill-opacity:0.5}"), "{name}");
                // Every class used is defined, every class defined is used.
                let used = names_after(&text(&svg), "class=\"", '"');
                let defined = names_after(&css, ".", '{');
                assert_eq!(used, defined, "{name}");
                assert_eq!(used.len(), if shared { 5 } else { 6 }, "{name}"); // p, r, h0 and the pens' colours
            }
        }
        // A see-through paper (Excalidraw takes any colour) is opaque in the dark colours.
        let mut see_through = d.clone();
        see_through.paper = "#ffffff80".into();
        let with_paper = svg_of(&see_through);
        if d.theme == PaperTheme::Dark {
            assert!(contains(&with_paper, "fill=\"#121212\""), "{name}");
        }
        if d.theme == PaperTheme::Auto {
            assert!(contains(&with_paper, ".p{fill:#121212}"), "{name}");
        }
        assert!(!contains(&with_paper, "#12121280"), "{name}");
    }
}

#[test]
fn dark_svg_colours() {
    let h: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" \
                     xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 100 60\">";
    let dk = |c: &str| dark_color(c, "");
    type Row = (&'static str, Vec<u8>, Vec<String>, Vec<String>);
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<String>>();
    let rows: Vec<Row> = vec![
        (
            "paper and a line",
            cat(&[
                h,
                b"<rect width=\"100\" height=\"60\" fill=\"#ffffff\"/>\
                  <path d=\"M0,0 L10,10\" stroke=\"#1E1E1E\" fill=\"none\"/></svg>",
            ]),
            vec![
                "fill=\"#121212\"".into(),
                format!("stroke=\"{}\"", dk("#1e1e1e")),
                "fill=\"none\"".into(),
            ],
            s(&["#ffffff", "#1E1E1E"]),
        ),
        (
            "style attribute",
            cat(&[
                h,
                b"<rect style=\"fill: #fff; stroke:#1f2430;stroke-width:2\" width=\"5\" height=\"5\"/></svg>",
            ]),
            s(&["fill: #121212; stroke:#caced8;stroke-width:2"]),
            s(&["#fff;"]),
        ),
        (
            "style sheet",
            cat(&[
                h,
                b"<defs><style>#ffffff{fill:#000} .a{fill:#ffffff} .b{stop-color: #c9d3e0} \
                  .c{background:#ffffff}</style></defs></svg>",
            ]),
            vec![
                format!("#ffffff{{fill:{}}}", dk("#000")),
                ".a{fill:#121212}".into(),
                ".b{stop-color: #323a45}".into(),
                ".c{background:#ffffff}".into(),
            ],
            vec![],
        ),
        (
            "gradient",
            cat(&[
                h,
                b"<linearGradient id=\"g\"><stop offset=\"0\" stop-color=\"#ffffff\"/></linearGradient>\
                  <rect fill=\"url(#g)\" width=\"5\" height=\"5\"/></svg>",
            ]),
            s(&["stop-color=\"#121212\"", "fill=\"url(#g)\""]),
            s(&["#ffffff"]),
        ),
        // Not colours Brulion reads: as they are.
        (
            "other values",
            cat(&[
                h,
                b"<rect fill=\"currentColor\" stroke=\"transparent\" color=\"red\" width=\"1\" height=\"1\"/>\
                  <rect fill=\"#12\" stroke=\"#ffffff80\" width=\"1\" height=\"1\"/></svg>",
            ]),
            s(&[
                "fill=\"currentColor\"",
                "stroke=\"transparent\"",
                "color=\"red\"",
                "fill=\"#12\"",
                "stroke=\"#12121280\"",
            ]),
            vec![],
        ),
        // A pasted photo and an emoji keep their own colours; the scene in the comments is kept.
        (
            "picture, text, scene",
            cat(&[
                h,
                "<!-- svg-source:excalidraw --><metadata><!-- payload-start -->eyJ0eXBlIjoi<!-- \
                 payload-end --></metadata><image x=\"1\" y=\"1\" width=\"9\" height=\"9\" \
                 xlink:href=\"data:image/png;base64,iVBORw0KGgo=\"/><text fill=\"#c92a2a\" \
                 font-family=\"Virgil, Segoe UI Emoji\">😀 zażółć &amp; &lt;gęślą&gt;</text></svg>"
                    .as_bytes(),
            ]),
            vec![
                "<!-- svg-source:excalidraw -->".into(),
                "<!-- payload-start -->eyJ0eXBlIjoi<!-- payload-end -->".into(),
                "xlink:href=\"data:image/png;base64,iVBORw0KGgo=\"".into(),
                format!("fill=\"{}\"", dk("#c92a2a")),
                "😀 zażółć &amp; &lt;gęślą&gt;</text>".into(),
                "xmlns:xlink=\"http://www.w3.org/1999/xlink\"".into(),
            ],
            s(&["#c92a2a"]),
        ),
    ];
    for (name, svg, expected, gone) in rows {
        let dark = dark_svg(&svg);
        assert!(dark.is_some(), "{name}");
        let Some(dark) = dark else { continue };
        for e in &expected {
            assert!(contains(&dark, e), "{name}: {e}\n in \n{}", text(&dark));
        }
        for g in &gone {
            assert!(!contains(&dark, g), "{name}: {g}\n in \n{}", text(&dark));
        }
        // Still the same picture: well-formed, the same elements.
        let (a, b) = (check_svg(&svg), check_svg(&dark));
        assert!(a.well_formed && b.well_formed, "{name}");
        assert_eq!(b.starts, a.starts, "{name}");
    }
}

#[test]
fn dark_svg_of_excalidraw_and_broken() {
    // Excalidraw's own file (shapes): every colour mapped, the scene kept byte for byte.
    let mixed = fixture("excalidraw_mixed.svg");
    let dark = dark_svg(&mixed);
    assert!(dark.is_some());
    let dark = dark.unwrap_or_default();
    assert!(contains(&dark, "fill=\"#121212\""));
    assert!(contains(
        &dark,
        format!("stroke=\"{}\"", dark_color("#1e1e1e", ""))
    ));
    assert!(svg_payload(&mixed).is_ok() && svg_payload(&dark) == svg_payload(&mixed));
    // Brulion's own dark picture would turn light: only for pictures not yet dark.
    assert!(dark_svg(&svg_of(&two_strokes())).is_some_and(|d| contains(&d, "fill=\"#121212\"")));
    // Not well-formed: nothing (the caller falls back to the filter per pixel).
    assert!(dark_svg(b"<svg><rect fill=\"#fff\"></svg>").is_none());
    assert!(dark_svg(b"\x89PNG za\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87").is_none());
    assert!(dark_svg(b"").is_none_or(|d| d.is_empty()));
    assert!(dark_svg(b"<svg>&nieznana;</svg>").is_none());
}

#[test]
fn svg_auto_golden() {
    // The file a two-stroke drawing gives as the app writes it by default (Auto): byte for byte
    // (the browser check, tests/app/drawing/svg-theme-check.mjs, loads it). (The C++ test
    // rewrites the golden under BRULION_UPDATE_GOLDEN; this one only compares.)
    let svg = svg_of(&two_strokes());
    let golden = fixture("auto_theme.svg");
    assert!(svg == golden, "{}", text(&svg));
    assert_eq!(read_drawing(&golden).map(|d| d.theme), Ok(PaperTheme::Auto));
}

#[test]
fn picture_rect_matches_svg_root() {
    let rows = [
        ("empty", 0, 0.0),
        ("one", 1, 10.5),
        ("left of the origin", 3, -812.37),
        ("far", 2, 98765.4),
    ];
    for (name, strokes, x) in rows {
        let mut d = Drawing::default();
        for i in 0..strokes {
            let fi = f64::from(i);
            d.strokes.push(wavy_stroke(
                &format!("ż{i}"),
                x + fi * 17.0,
                x / 3.0 + fi * 9.0,
                12,
                i % 2 != 0,
            ));
        }
        let r = picture_rect(&d);
        let check = check_svg(&svg_of(&d));
        assert_eq!(r.width() as i32, check.root_int("width"), "{name}");
        assert_eq!(r.height() as i32, check.root_int("height"), "{name}");
        assert_eq!(r.width(), r.width().round(), "{name}");
        if strokes == 0 {
            assert_eq!(
                r,
                geom::Rect::new(0.0, 0.0, f64::from(EMPTY_WIDTH), f64::from(EMPTY_HEIGHT)),
                "{name}"
            );
        } else {
            let b = bounds(&d);
            assert!(rect_contains(&r, &b), "{name}");
            assert!((r.left() - (b.left() - SVG_MARGIN)).abs() <= 1.0, "{name}");
            assert!(
                (r.bottom() - (b.bottom() + SVG_MARGIN)).abs() <= 1.0,
                "{name}"
            );
        }
    }
}

const EMPTY_SCENE: &[u8] = br#"{"type":"excalidraw","version":2,"elements":[]}"#;

#[test]
fn svg_with_scene() {
    // The picture, the bytes up to the end of its root's start tag (kept), the bytes after it as
    // they must follow the inserted scene (a scene the picture had removed).
    // Trilium's canvas export (TriliumNext: its own class and the dark filter for browsers).
    let trilium: &[u8] =
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" class=\"trilium-drawing-picture\" \
                           width=\"100\" height=\"60\" viewBox=\"0 0 100 60\">";
    let body = "<style>@media (prefers-color-scheme: dark){svg.trilium-drawing-picture{filter:\
                invert(93%) hue-rotate(180deg)}}</style><rect x=\"5\" y=\"5\" width=\"90\" \
                height=\"50\" fill=\"none\" stroke=\"#1e1e1e\"/><text x=\"20\" y=\"35\">Grządka \
                &amp; żółw</text></svg>"
        .as_bytes();
    let prolog = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n<!-- Zażółć gęślą \
                  jaźń > ąę -->\n"
        .as_bytes();
    let doctype: &[u8] = b"<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \
                           \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n";
    let quoted = "<svg xmlns=\"http://www.w3.org/2000/svg\" data-a=\"1>0\" data-b='/>' \
                  aria-label=\"Szkic &gt; ćwiczeń\" width=\"40\" height=\"30\">"
        .as_bytes();
    let crlf: &[u8] =
        b"<?xml version=\"1.0\"?>\r\n<svg\r\n  xmlns=\"http://www.w3.org/2000/svg\"\r\n  \
                        width=\"100\"\r\n  height=\"60\">";
    let bare: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\">";
    let prefixed: &[u8] = b"<svg:svg xmlns:svg=\"http://www.w3.org/2000/svg\" width=\"9\">";
    // An entity in the root's attributes: the tag still ends where its '>' is.
    let entity = "<!DOCTYPE svg [<!ENTITY nazwa \"Szkic grządek\">]>\n<svg \
                  xmlns=\"http://www.w3.org/2000/svg\" aria-label=\"&nazwa;\" width=\"9\">"
        .as_bytes();
    // An export that had a scene already (excalidraw.com's "Embed scene"): one scene after.
    let excalidraw: &[u8] =
        b"<svg version=\"1.1\" xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 9 9\" \
                              width=\"9\" height=\"9\">";
    // Another program's comments named like a payload are its own: kept (a scene is only what
    // Excalidraw writes — those comments and the base64 between them).
    let other: &[u8] =
        b"<!-- payload-type:text/plain --><rect id=\"keep\"/><!-- payload-end --></svg>";
    let scene = cat(&[
        b"<!-- payload-type:application/vnd.excalidraw+json --><!-- payload-version:2 -->\
          <!-- payload-start -->",
        &encode_payload(EMPTY_SCENE),
        b"<!-- payload-end -->",
    ]);
    let cdata: &[u8] = b"<style><![CDATA[/* <!-- payload-type:x */]]></style><rect id=\"keep\"/>";
    let smiley = fixture("smiley_embedded_v2.svg");
    let smiley_root = find(&smiley, b">", 0).map_or(0, |p| p + 1);
    let smiley_from = find(&smiley, b"<!-- payload-type:", 0).unwrap_or(0);
    let smiley_to = find(&smiley, b"<!-- payload-end -->", 0).map_or(0, |p| p + 20);
    // (name, picture, before, rest)
    type Row = (&'static str, Vec<u8>, Vec<u8>, Vec<u8>);
    let rows: Vec<Row> = vec![
        ("Trilium", cat(&[trilium, body]), trilium.to_vec(), body.to_vec()),
        (
            "prolog and a comment",
            cat(&[prolog, trilium, body]),
            cat(&[prolog, trilium]),
            body.to_vec(),
        ),
        ("doctype", cat(&[doctype, trilium, body]), cat(&[doctype, trilium]), body.to_vec()),
        (
            "BOM",
            cat(&[b"\xEF\xBB\xBF", trilium, body]),
            cat(&[b"\xEF\xBB\xBF", trilium]),
            body.to_vec(),
        ),
        ("> in attributes", cat(&[quoted, body]), quoted.to_vec(), body.to_vec()),
        (
            "CRLF",
            cat(&[crlf, b"\r\n<rect width=\"5\" height=\"5\"/>\r\n</svg>\r\n"]),
            crlf.to_vec(),
            b"\r\n<rect width=\"5\" height=\"5\"/>\r\n</svg>\r\n".to_vec(),
        ),
        (
            "no size (an export without it)",
            cat(&[bare, b"<rect/></svg>"]),
            bare.to_vec(),
            b"<rect/></svg>".to_vec(),
        ),
        (
            "namespace prefix",
            cat(&[prefixed, b"<svg:rect/></svg:svg>"]),
            prefixed.to_vec(),
            b"<svg:rect/></svg:svg>".to_vec(),
        ),
        (
            "entity in the root",
            cat(&[entity, b"<rect/></svg>"]),
            entity.to_vec(),
            b"<rect/></svg>".to_vec(),
        ),
        (
            "a scene already",
            cat(&[
                excalidraw,
                b"<!-- svg-source:excalidraw --><metadata>\
                  <!-- payload-type:application/vnd.excalidraw+json --><!-- payload-version:2 -->\
                  <!-- payload-start -->",
                &encode_payload(EMPTY_SCENE),
                b"<!-- payload-end --></metadata><rect/></svg>",
            ]),
            excalidraw.to_vec(),
            b"<!-- svg-source:excalidraw --><metadata></metadata><rect/></svg>".to_vec(),
        ),
        (
            "another program's payload comments",
            cat(&[bare, other]),
            bare.to_vec(),
            other.to_vec(),
        ),
        (
            "a payload's start in CDATA, a scene after it",
            cat(&[bare, cdata, b"<metadata>", &scene, b"</metadata></svg>"]),
            bare.to_vec(),
            cat(&[cdata, b"<metadata></metadata></svg>"]),
        ),
        // A scene inside CDATA (or any text): the comments and the base64 go, the CDATA stays.
        (
            "a scene in CDATA",
            cat(&[bare, b"<style><![CDATA[", &scene, b"]]></style><rect/></svg>"]),
            bare.to_vec(),
            b"<style><![CDATA[]]></style><rect/></svg>".to_vec(),
        ),
        (
            "a scene without its version, with line breaks",
            cat(&[
                bare,
                b"<metadata>\n<!-- payload-type:application/vnd.excalidraw+json -->\n<!-- payload-start \
                  -->\nQUJD\r\nREVG\n<!-- payload-end -->\n</metadata></svg>",
            ]),
            bare.to_vec(),
            b"<metadata>\n\n</metadata></svg>".to_vec(),
        ),
        (
            "two scenes",
            cat(&[bare, &scene, b"<rect/>", &scene, b"</svg>"]),
            bare.to_vec(),
            b"<rect/></svg>".to_vec(),
        ),
        (
            "excalidraw.com's export with a scene",
            smiley.clone(),
            smiley[..smiley_root].to_vec(),
            cat(&[&smiley[smiley_root..smiley_from], &smiley[smiley_to..]]),
        ),
    ];
    let mut d = Drawing {
        strokes: vec![
            wavy_stroke("źdźbło", 10.0, 12.0, 20, true),
            wavy_stroke("łodyga", 4.0, 30.0, 9, false),
        ],
        ..Default::default()
    };
    let mut frame = Object::new();
    frame.insert("type", "frame");
    frame.insert("id", "ramka-ż");
    frame.insert("x", 0);
    frame.insert("y", 0);
    frame.insert("width", 50);
    frame.insert("height", 40);
    d.foreign.push(Value::Object(frame));
    for (name, picture, before, rest) in rows {
        let out = brulion_drawing::svgwrite::svg_with_scene(&picture, &d);
        assert!(out.is_some(), "{name}");
        let Some(out) = out else { continue };
        // The picture's bytes before and after the scene, as they were.
        assert!(out.starts_with(&before), "{name}: {}", text(&out));
        let metadata_end = find(&out, b"</metadata>\n", before.len()).map(|p| p + 12);
        assert!(metadata_end.is_some_and(|e| e > before.len()), "{name}");
        let after = out
            .get(metadata_end.unwrap_or_default()..)
            .unwrap_or_default();
        assert!(after == rest, "{name}: {} != {}", text(after), text(&rest));
        assert_eq!(
            count(&out, b"payload-type:application/vnd.excalidraw+json"),
            1,
            "{name}"
        );
        assert_eq!(count(&out, b"<!-- svg-source:excalidraw -->"), 1, "{name}");
        assert!(looks_like_excalidraw_svg(head(&out)), "{name}");
        assert!(check_svg(&out).well_formed, "{name}");
        // The drawing, read back.
        let read = read_drawing(&out).expect("read back");
        assert_eq!(read.strokes.len(), 2, "{name}");
        assert_eq!(read.strokes[0].id, "źdźbło", "{name}");
        assert_eq!(read.strokes[1].id, "łodyga", "{name}");
        assert_eq!(read.foreign.len(), 1, "{name}");
        assert_eq!(read.foreign[0].get("id").to_qstring(), "ramka-ż", "{name}");
        assert_eq!(scene_json(&read), scene_json(&d), "{name}");
        // Deterministic (an import twice stores the file once).
        assert_eq!(
            brulion_drawing::svgwrite::svg_with_scene(&picture, &d),
            Some(out),
            "{name}"
        );
    }
}

#[test]
fn svg_with_scene_refuses() {
    let ns: &[u8] = b"xmlns=\"http://www.w3.org/2000/svg\"";
    let scene = cat(&[
        b"<!-- payload-type:application/vnd.excalidraw+json --><!-- payload-version:2 -->\
          <!-- payload-start -->",
        &encode_payload(EMPTY_SCENE),
        b"<!-- payload-end -->",
    ]);
    let rows: Vec<(&str, Vec<u8>)> = vec![
        ("empty", vec![]),
        ("not XML", "zażółć gęślą jaźń".as_bytes().to_vec()),
        ("PNG", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec()),
        (
            "HTML",
            cat(&[b"<html><body><svg ", ns, b" width=\"5\"></svg></body></html>"]),
        ),
        ("self-closing", cat(&[b"<svg ", ns, b"/>"])),
        (
            "self-closing with a size",
            cat(&[b"<svg ", ns, b" width=\"5\" height=\"5\" />"]),
        ),
        // A picture of an empty scene (new Trilium).
        (
            "width and height 0",
            cat(&[b"<svg ", ns, b" width=\"0\" height=\"0\"></svg>"]),
        ),
        (
            "height 0px",
            cat(&[b"<svg ", ns, b" width=\"10\" height=\"0px\"></svg>"]),
        ),
        (
            "negative width",
            cat(&[b"<svg ", ns, b" width=\"-4\" height=\"3\"></svg>"]),
        ),
        ("unterminated tag", cat(&[b"<svg ", ns, b" width=\"5\""])),
        (
            "unterminated attribute",
            cat(&[b"<svg ", ns, b" width=\"5><rect/></svg>"]),
        ),
        (
            "root tag after 4 KB of comments",
            cat(&[b"<!--", &[b'x'; 4000], b"-->\n<svg ", ns, b" width=\"5\"></svg>"]),
        ),
        (
            "root tag longer than the head",
            cat(&[b"<svg ", ns, b" data-x=\"", &[b'y'; 3700], b"\"></svg>"]),
        ),
        (
            "bytes that are no UTF-8 before the root",
            cat(&[b"<!-- \xff\xfe -->\n<svg ", ns, b" width=\"5\"></svg>"]),
        ),
        (
            "a scene's marker before the root",
            cat(&[
                b"<!-- payload-type:application/vnd.excalidraw+json -->\n<svg ",
                ns,
                b"></svg>",
            ]),
        ),
        (
            "a marker of no whole scene",
            cat(&[
                b"<svg ",
                ns,
                b"><!-- payload-type:application/vnd.excalidraw+json --></svg>",
            ]),
        ),
        // Not a scene as Excalidraw writes it: removing it would remove the picture's content.
        (
            "an element inside a scene",
            cat(&[
                b"<svg ",
                ns,
                b"><!-- payload-type:application/vnd.excalidraw+json --><!-- payload-start --><rect \
                  id=\"keep\"/>QUJD<!-- payload-end --></svg>",
            ]),
        ),
        (
            "a scene's type outside a comment",
            cat(&[
                b"<svg ",
                ns,
                b"><desc>payload-type:application/vnd.excalidraw+json</desc><rect/></svg>",
            ]),
        ),
        (
            "a scene's type with no start",
            cat(&[
                b"<svg ",
                ns,
                b"><!-- payload-type:application/vnd.excalidraw+json --><!-- payload-version:2 -->QUJD\
                  <!-- payload-end --></svg>",
            ]),
        ),
        (
            "a version that is no number",
            cat(&[
                b"<svg ",
                ns,
                b"><!-- payload-type:application/vnd.excalidraw+json --><!-- payload-version:dwa -->\
                  <!-- payload-start -->QUJD<!-- payload-end --></svg>",
            ]),
        ),
        // The bytes around a removed scene would make a marker of their own.
        (
            "a marker made by a removal",
            cat(&[
                b"<svg ",
                ns,
                b"><!-- payload-ty<!-- payload-type:application/vnd.excalidraw+json --><!-- \
                  payload-start -->QUJD<!-- payload-end -->pe:application/vnd.excalidraw+json --></svg>",
            ]),
        ),
        // Nor may they make the end of a CDATA section or of a processing instruction: the rest
        // of the picture would be read another way (or not at all).
        (
            "a CDATA end made by a removal",
            cat(&[
                b"<svg ",
                ns,
                b"><style><![CDATA[a]]",
                &scene,
                b">b]]></style><rect/></svg>",
            ]),
        ),
        (
            "a CDATA end made in text by a removal",
            cat(&[
                b"<svg ",
                ns,
                "><desc>żółw ]]".as_bytes(),
                &scene,
                b"></desc><rect/></svg>",
            ]),
        ),
        (
            "a CDATA end made by two removals",
            cat(&[
                b"<svg ",
                ns,
                b"><desc>]",
                &scene,
                b"]",
                &scene,
                b"></desc><rect/></svg>",
            ]),
        ),
        (
            "a processing instruction's end made by a removal",
            cat(&[
                b"<svg ",
                ns,
                b"><?brulion ?",
                &scene,
                b"><rect id=\"new\"/>?><rect/></svg>",
            ]),
        ),
        ("undeclared prefix", b"<svg:svg width=\"5\"></svg:svg>".to_vec()),
        // An entity expanding beyond QXmlStreamReader's limit (4096 characters).
        (
            "entity expansion",
            cat(&[
                b"<!DOCTYPE svg [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;\">\
                  <!ENTITY c \"&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;\"><!ENTITY d \
                  \"&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;\">]><svg ",
                ns,
                b" aria-label=\"&d;\"></svg>",
            ]),
        ),
    ];
    let d = Drawing {
        strokes: vec![wavy_stroke("ż", 0.0, 0.0, 8, false)],
        ..Default::default()
    };
    for (name, picture) in rows {
        assert!(
            brulion_drawing::svgwrite::svg_with_scene(&picture, &d).is_none(),
            "{name}"
        );
    }
}

#[test]
fn svg_with_scene_of_random_bytes() {
    // Damaged pictures: a file or nothing, never a crash; a file is always a drawing.
    let mut random = rand::rngs::StdRng::seed_from_u64(20261028);
    let d = Drawing {
        strokes: vec![wavy_stroke("a", 0.0, 0.0, 12, false)],
        ..Default::default()
    };
    let picture = "<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" \
                   width=\"100\" height=\"60\"><rect x=\"5\" y=\"5\" width=\"90\" height=\"50\"/>\
                   <text x=\"20\" y=\"35\">Grządka</text></svg>"
        .as_bytes();
    // (And one with a scene of its own, replaced.)
    let at = find(picture, b"<rect", 0).unwrap_or(0);
    let with_scene = cat(&[
        &picture[..at],
        b"<metadata><!-- payload-type:application/vnd.excalidraw+json --><!-- \
          payload-version:2 --><!-- payload-start -->",
        &encode_payload(EMPTY_SCENE),
        b"<!-- payload-end --></metadata>",
        &picture[at..],
    ]);
    let mut made = 0;
    for i in 0..1000 {
        let mut bytes = if i % 2 != 0 {
            with_scene.clone()
        } else {
            picture.to_vec()
        };
        let damage = 1 + random.random_range(0..6);
        for _ in 0..damage {
            let at = random.random_range(0..bytes.len());
            bytes[at] = random.random::<u8>();
        }
        if i % 4 == 0 {
            let len = random.random_range(0..bytes.len());
            bytes.truncate(len);
        }
        if let Some(out) = brulion_drawing::svgwrite::svg_with_scene(&bytes, &d) {
            made += 1;
            let read = read_drawing(&out);
            assert!(read.is_ok(), "{}", text(&out));
            assert_eq!(read.map(|r| r.strokes.len()), Ok(1));
            // A well-formed picture stays well-formed.
            if check_svg(&bytes).well_formed {
                assert!(check_svg(&out).well_formed, "{}", text(&out));
            }
        }
    }
    eprintln!("svg_with_scene_of_random_bytes: {made} of 1000 made a file");
}

#[test]
fn random_input_never_crashes() {
    // Random bytes, and random damage to a valid file, as a sync conflict or a bad copy may give.
    let mut random = rand::rngs::StdRng::seed_from_u64(20261027);
    let d = Drawing {
        strokes: vec![
            wavy_stroke("a", 0.0, 0.0, 30, false),
            wavy_stroke("b", 5.0, 9.0, 12, true),
        ],
        ..Default::default()
    };
    let svg = svg_of(&d);
    // (Shapes, arrows, text and pictures too: Excalidraw's file and Brulion's of it.)
    let shapes = fixture("excalidraw_shapes.excalidraw");
    let shapes_svg = svg_of(&read_drawing(&shapes).expect("the shapes"));
    for i in 0..300 {
        let mut bytes = match i % 3 {
            1 => shapes.clone(),
            2 => shapes_svg.clone(),
            _ => svg.clone(),
        };
        let damage = 1 + random.random_range(0..8);
        for _ in 0..damage {
            let at = random.random_range(0..bytes.len());
            bytes[at] = random.random::<u8>();
        }
        if i % 3 == 0 {
            let len = random.random_range(0..bytes.len());
            bytes.truncate(len);
        }
        if let Ok(got) = read_drawing(&bytes) {
            let _ = svg_of(&got);
        }
    }
    for _ in 0..100 {
        let len = random.random_range(0..2000);
        let bytes: Vec<u8> = (0..len).map(|_| random.random::<u8>()).collect();
        let _ = read_drawing(&bytes);
    }
}
