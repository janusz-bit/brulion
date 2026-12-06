//! HTML parsed into a tree of elements and text (`htmldom.h`, `htmldom.cpp`).
//!
//! HTML comes from anywhere (imports, the Web Clipper, other apps' clipboards), so the parser never
//! fails and never loads anything: a tokenizer after HTML's (tags with quoted, unquoted and bare
//! attributes, comments, doctypes, CDATA, character references — HTML 4's named ones and numeric
//! ones —, raw text in script / style / xmp / iframe / noembed / noframes / noscript, the title's
//! and a textarea's text with references decoded) and a tree builder with HTML's implicit ends (a
//! block start ends an open paragraph, a list item the previous item, a cell the previous cell, a
//! row the previous row; void elements have no content; an end tag with no open element of its
//! name is ignored, one with an open element closes everything above it). Linear time; elements
//! nested deeper than `max_depth` lose their tags (their content stays), so walking the tree
//! recursively stays shallow.
//!
//! Differences from the C++ (pinned by tests): positions are UTF-8 byte offsets; the end tag of a
//! raw-text element (`</script`) is found ASCII case-insensitively (Qt folds more: `</ſcript>` ends
//! a script in the C++ only); a reference's `;` is looked for within 33 UTF-16 units, as there.

use std::collections::HashMap;

use brulion_util::unicode::to_lower;

/// HTML 4's named character references (and XHTML's `&apos;`), sorted by name.
const NAMED: &[(&str, u32)] = &[
    ("AElig", 0xC6),
    ("Aacute", 0xC1),
    ("Acirc", 0xC2),
    ("Agrave", 0xC0),
    ("Alpha", 0x391),
    ("Aring", 0xC5),
    ("Atilde", 0xC3),
    ("Auml", 0xC4),
    ("Beta", 0x392),
    ("Ccedil", 0xC7),
    ("Chi", 0x3A7),
    ("Dagger", 0x2021),
    ("Delta", 0x394),
    ("ETH", 0xD0),
    ("Eacute", 0xC9),
    ("Ecirc", 0xCA),
    ("Egrave", 0xC8),
    ("Epsilon", 0x395),
    ("Eta", 0x397),
    ("Euml", 0xCB),
    ("Gamma", 0x393),
    ("Iacute", 0xCD),
    ("Icirc", 0xCE),
    ("Igrave", 0xCC),
    ("Iota", 0x399),
    ("Iuml", 0xCF),
    ("Kappa", 0x39A),
    ("Lambda", 0x39B),
    ("Mu", 0x39C),
    ("Ntilde", 0xD1),
    ("Nu", 0x39D),
    ("OElig", 0x152),
    ("Oacute", 0xD3),
    ("Ocirc", 0xD4),
    ("Ograve", 0xD2),
    ("Omega", 0x3A9),
    ("Omicron", 0x39F),
    ("Oslash", 0xD8),
    ("Otilde", 0xD5),
    ("Ouml", 0xD6),
    ("Phi", 0x3A6),
    ("Pi", 0x3A0),
    ("Prime", 0x2033),
    ("Psi", 0x3A8),
    ("Rho", 0x3A1),
    ("Scaron", 0x160),
    ("Sigma", 0x3A3),
    ("THORN", 0xDE),
    ("Tau", 0x3A4),
    ("Theta", 0x398),
    ("Uacute", 0xDA),
    ("Ucirc", 0xDB),
    ("Ugrave", 0xD9),
    ("Upsilon", 0x3A5),
    ("Uuml", 0xDC),
    ("Xi", 0x39E),
    ("Yacute", 0xDD),
    ("Yuml", 0x178),
    ("Zeta", 0x396),
    ("aacute", 0xE1),
    ("acirc", 0xE2),
    ("acute", 0xB4),
    ("aelig", 0xE6),
    ("agrave", 0xE0),
    ("alefsym", 0x2135),
    ("alpha", 0x3B1),
    ("amp", 0x26),
    ("and", 0x2227),
    ("ang", 0x2220),
    ("apos", 0x27),
    ("aring", 0xE5),
    ("asymp", 0x2248),
    ("atilde", 0xE3),
    ("auml", 0xE4),
    ("bdquo", 0x201E),
    ("beta", 0x3B2),
    ("brvbar", 0xA6),
    ("bull", 0x2022),
    ("cap", 0x2229),
    ("ccedil", 0xE7),
    ("cedil", 0xB8),
    ("cent", 0xA2),
    ("chi", 0x3C7),
    ("circ", 0x2C6),
    ("clubs", 0x2663),
    ("cong", 0x2245),
    ("copy", 0xA9),
    ("crarr", 0x21B5),
    ("cup", 0x222A),
    ("curren", 0xA4),
    ("dArr", 0x21D3),
    ("dagger", 0x2020),
    ("darr", 0x2193),
    ("deg", 0xB0),
    ("delta", 0x3B4),
    ("diams", 0x2666),
    ("divide", 0xF7),
    ("eacute", 0xE9),
    ("ecirc", 0xEA),
    ("egrave", 0xE8),
    ("empty", 0x2205),
    ("emsp", 0x2003),
    ("ensp", 0x2002),
    ("epsilon", 0x3B5),
    ("equiv", 0x2261),
    ("eta", 0x3B7),
    ("eth", 0xF0),
    ("euml", 0xEB),
    ("euro", 0x20AC),
    ("exist", 0x2203),
    ("fnof", 0x192),
    ("forall", 0x2200),
    ("frac12", 0xBD),
    ("frac14", 0xBC),
    ("frac34", 0xBE),
    ("frasl", 0x2044),
    ("gamma", 0x3B3),
    ("ge", 0x2265),
    ("gt", 0x3E),
    ("hArr", 0x21D4),
    ("harr", 0x2194),
    ("hearts", 0x2665),
    ("hellip", 0x2026),
    ("iacute", 0xED),
    ("icirc", 0xEE),
    ("iexcl", 0xA1),
    ("igrave", 0xEC),
    ("image", 0x2111),
    ("infin", 0x221E),
    ("int", 0x222B),
    ("iota", 0x3B9),
    ("iquest", 0xBF),
    ("isin", 0x2208),
    ("iuml", 0xEF),
    ("kappa", 0x3BA),
    ("lArr", 0x21D0),
    ("lambda", 0x3BB),
    ("lang", 0x2329),
    ("laquo", 0xAB),
    ("larr", 0x2190),
    ("lceil", 0x2308),
    ("ldquo", 0x201C),
    ("le", 0x2264),
    ("lfloor", 0x230A),
    ("lowast", 0x2217),
    ("loz", 0x25CA),
    ("lrm", 0x200E),
    ("lsaquo", 0x2039),
    ("lsquo", 0x2018),
    ("lt", 0x3C),
    ("macr", 0xAF),
    ("mdash", 0x2014),
    ("micro", 0xB5),
    ("middot", 0xB7),
    ("minus", 0x2212),
    ("mu", 0x3BC),
    ("nabla", 0x2207),
    ("nbsp", 0xA0),
    ("ndash", 0x2013),
    ("ne", 0x2260),
    ("ni", 0x220B),
    ("not", 0xAC),
    ("notin", 0x2209),
    ("nsub", 0x2284),
    ("ntilde", 0xF1),
    ("nu", 0x3BD),
    ("oacute", 0xF3),
    ("ocirc", 0xF4),
    ("oelig", 0x153),
    ("ograve", 0xF2),
    ("oline", 0x203E),
    ("omega", 0x3C9),
    ("omicron", 0x3BF),
    ("oplus", 0x2295),
    ("or", 0x2228),
    ("ordf", 0xAA),
    ("ordm", 0xBA),
    ("oslash", 0xF8),
    ("otilde", 0xF5),
    ("otimes", 0x2297),
    ("ouml", 0xF6),
    ("para", 0xB6),
    ("part", 0x2202),
    ("permil", 0x2030),
    ("perp", 0x22A5),
    ("phi", 0x3C6),
    ("pi", 0x3C0),
    ("piv", 0x3D6),
    ("plusmn", 0xB1),
    ("pound", 0xA3),
    ("prime", 0x2032),
    ("prod", 0x220F),
    ("prop", 0x221D),
    ("psi", 0x3C8),
    ("quot", 0x22),
    ("rArr", 0x21D2),
    ("radic", 0x221A),
    ("rang", 0x232A),
    ("raquo", 0xBB),
    ("rarr", 0x2192),
    ("rceil", 0x2309),
    ("rdquo", 0x201D),
    ("real", 0x211C),
    ("reg", 0xAE),
    ("rfloor", 0x230B),
    ("rho", 0x3C1),
    ("rlm", 0x200F),
    ("rsaquo", 0x203A),
    ("rsquo", 0x2019),
    ("sbquo", 0x201A),
    ("scaron", 0x161),
    ("sdot", 0x22C5),
    ("sect", 0xA7),
    ("shy", 0xAD),
    ("sigma", 0x3C3),
    ("sigmaf", 0x3C2),
    ("sim", 0x223C),
    ("spades", 0x2660),
    ("sub", 0x2282),
    ("sube", 0x2286),
    ("sum", 0x2211),
    ("sup", 0x2283),
    ("sup1", 0xB9),
    ("sup2", 0xB2),
    ("sup3", 0xB3),
    ("supe", 0x2287),
    ("szlig", 0xDF),
    ("tau", 0x3C4),
    ("there4", 0x2234),
    ("theta", 0x3B8),
    ("thetasym", 0x3D1),
    ("thinsp", 0x2009),
    ("thorn", 0xFE),
    ("tilde", 0x2DC),
    ("times", 0xD7),
    ("trade", 0x2122),
    ("uArr", 0x21D1),
    ("uacute", 0xFA),
    ("uarr", 0x2191),
    ("ucirc", 0xFB),
    ("ugrave", 0xF9),
    ("uml", 0xA8),
    ("upsih", 0x3D2),
    ("upsilon", 0x3C5),
    ("uuml", 0xFC),
    ("weierp", 0x2118),
    ("xi", 0x3BE),
    ("yacute", 0xFD),
    ("yen", 0xA5),
    ("yuml", 0xFF),
    ("zeta", 0x3B6),
    ("zwj", 0x200D),
    ("zwnj", 0x200C),
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Attribute {
    /// Lower case.
    pub name: String,
    /// Character references decoded; "" for an attribute without a value.
    pub value: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NodeKind {
    #[default]
    Element,
    Text,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Node {
    pub kind: NodeKind,
    /// An element's tag name, lower case ("" for the root).
    pub name: String,
    /// An element's, in order; the first of a name wins.
    pub attributes: Vec<Attribute>,
    /// A text node's characters (references decoded).
    pub text: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
}

impl Node {
    pub fn is_element(&self, tag: &str) -> bool {
        self.kind == NodeKind::Element && self.name == tag
    }

    /// The value of attribute `name` (lower case), `None` when it has none.
    pub fn attribute(&self, attribute_name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|a| a.name == attribute_name)
            .map(|a| a.value.as_str())
    }
}

/// A parsed document: node 0 is the root (an element without a name) holding the top-level nodes.
#[derive(Debug, Clone)]
pub struct Document {
    nodes: Vec<Node>,
}

impl Document {
    /// The tree of `html`.
    pub fn parse(html: &str, max_depth: i32) -> Document {
        TreeBuilder::new(html, max_depth).run()
    }

    pub fn node(&self, index: usize) -> &Node {
        &self.nodes[index]
    }

    pub fn size(&self) -> usize {
        self.nodes.len()
    }

    /// The document's `<title>` (its text, whitespace collapsed), empty when none.
    pub fn title(&self) -> String {
        match self.find("title", 0) {
            Some(t) => brulion_qt::simplified(&self.text_of(t)),
            None => String::new(),
        }
    }

    /// The text of a node and everything under it, as written (no whitespace collapsed).
    pub fn text_of(&self, index: usize) -> String {
        let mut out = String::new();
        let mut stack = vec![index];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i];
            if n.kind == NodeKind::Text {
                out.push_str(&n.text);
                continue;
            }
            stack.extend(n.children.iter().rev());
        }
        out
    }

    /// The first element named `tag` under `from` (pre-order).
    pub fn find(&self, tag: &str, from: usize) -> Option<usize> {
        let mut stack = vec![from];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i];
            if i != from && n.is_element(tag) {
                return Some(i);
            }
            stack.extend(n.children.iter().rev());
        }
        None
    }
}

fn append_code_point(out: &mut String, c: u32) {
    match char::from_u32(c) {
        Some(ch) if c != 0 => out.push(ch),
        _ => out.push('\u{FFFD}'),
    }
}

/// A numeric reference's code point (`#261`, `#x105`), beyond the range when out of it; `None`
/// when it is no number.
fn numeric_reference(body: &str) -> Option<u32> {
    let b = body.as_bytes();
    let hex = b.len() > 1 && (b[1] == b'x' || b[1] == b'X');
    let digits = &b[if hex { 2 } else { 1 }..];
    if digits.is_empty() {
        return None;
    }
    let mut value: u64 = 0;
    for &c in digits {
        let d = match c {
            b'0'..=b'9' => u64::from(c - b'0'),
            b'a'..=b'f' if hex => u64::from(c - b'a' + 10),
            b'A'..=b'F' if hex => u64::from(c - b'A' + 10),
            _ => return None,
        };
        value = (value * if hex { 16 } else { 10 } + d).min(0x11_0000);
    }
    Some(value as u32)
}

/// The byte index of the first `;` within the first 33 UTF-16 units of `text`.
fn semicolon_within_window(text: &str) -> Option<usize> {
    let mut units = 0;
    for (i, c) in text.char_indices() {
        units += c.len_utf16();
        if units > 33 {
            return None;
        }
        if c == ';' {
            return Some(i);
        }
    }
    None
}

/// Character references in `text` decoded: HTML 4's named ones (`&amp;`, `&oacute;`, `&nbsp;`…;
/// case-sensitive, the `;` needed), numeric ones (`&#261;`, `&#x105;`; zero, surrogates and code
/// points beyond U+10FFFF become U+FFFD); anything else stays as written.
pub fn decode_character_references(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let Some(amp) = text[i..].find('&') else {
            out.push_str(&text[i..]);
            break;
        };
        out.push_str(&text[i..i + amp]);
        i += amp;
        // (A reference ends at its `;`, within 32 characters.)
        let after = &text[i + 1..];
        if let Some(semi) = semicolon_within_window(after).filter(|&s| s > 0) {
            let body = &after[..semi];
            if body.starts_with('#') {
                if let Some(code) = numeric_reference(body) {
                    append_code_point(&mut out, code);
                    i += semi + 2;
                    continue;
                }
            } else if let Ok(found) = NAMED.binary_search_by(|(name, _)| name.cmp(&body)) {
                append_code_point(&mut out, NAMED[found].1);
                i += semi + 2;
                continue;
            }
        }
        out.push('&');
        i += 1;
    }
    out
}

/// Is `tag` (lower case) a void element (`br`, `img`, `hr`, `input`…: never has content)?
pub fn is_void_element(tag: &str) -> bool {
    const VOID: [&str; 19] = [
        "area", "base", "basefont", "bgsound", "br", "col", "embed", "frame", "hr", "image", "img",
        "input", "keygen", "link", "meta", "param", "source", "track", "wbr",
    ];
    VOID.contains(&tag)
}

// Elements whose start ends an open paragraph (HTML's "closes a p element").
fn closes_paragraph(tag: &str) -> bool {
    const TAGS: [&str; 40] = [
        "address",
        "article",
        "aside",
        "blockquote",
        "center",
        "details",
        "dialog",
        "dir",
        "div",
        "dl",
        "fieldset",
        "figcaption",
        "figure",
        "footer",
        "form",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "header",
        "hgroup",
        "hr",
        "li",
        "listing",
        "main",
        "menu",
        "nav",
        "ol",
        "p",
        "plaintext",
        "pre",
        "search",
        "section",
        "summary",
        "table",
        "ul",
        "dd",
        "dt",
    ];
    TAGS.contains(&tag)
}

/// Raw text: no tags inside, up to the element's own end tag; the second result is true when
/// references are decoded in it (`title`, `textarea`).
fn raw_text(tag: &str) -> Option<bool> {
    if tag == "title" || tag == "textarea" {
        return Some(true);
    }
    [
        "script", "style", "xmp", "iframe", "noembed", "noframes", "noscript",
    ]
    .contains(&tag)
    .then_some(false)
}

fn is_name_start(c: u8) -> bool {
    c.is_ascii_alphabetic()
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

struct Open {
    /// Where what follows goes: its node, or (past the depth) its parent's.
    container: usize,
    name: String,
}

struct TreeBuilder<'a> {
    html: &'a str,
    bytes: &'a [u8],
    /// Where a byte is no more (unclosed quotes and tags in their thousands: no rescan of the rest
    /// for each).
    none_from: HashMap<u8, usize>,
    max_depth: usize,
    nodes: Vec<Node>,
    open: Vec<Open>,
    /// Open elements by name (a scope check without a walk).
    open_count: HashMap<String, i32>,
}

impl<'a> TreeBuilder<'a> {
    fn new(html: &'a str, max_depth: i32) -> Self {
        TreeBuilder {
            html,
            bytes: html.as_bytes(),
            none_from: HashMap::new(),
            max_depth: max_depth.max(1) as usize,
            nodes: vec![Node::default()],
            open: vec![Open {
                container: 0,
                name: String::new(),
            }],
            open_count: HashMap::new(),
        }
    }

    fn run(mut self) -> Document {
        let mut text_start = 0;
        let mut i = 0;
        while i < self.html.len() {
            let Some(lt) = self.html[i..].find('<').map(|p| p + i) else {
                break;
            };
            // (The text before it first; a `<` that starts no markup stays in the text.)
            let before = &self.html[text_start..lt];
            self.text(before, true);
            text_start = lt;
            match self.markup(lt) {
                None => i = lt + 1,
                Some(next) => {
                    i = next;
                    text_start = next;
                }
            }
        }
        let rest = &self.html[text_start..];
        self.text(rest, true);
        Document { nodes: self.nodes }
    }

    fn current(&self) -> usize {
        self.open.last().map_or(0, |o| o.container)
    }

    fn push(&mut self, node: Option<usize>, name: &str) {
        let container = node.unwrap_or_else(|| self.current());
        self.open.push(Open {
            container,
            name: name.to_owned(),
        });
        *self.open_count.entry(name.to_owned()).or_insert(0) += 1;
    }

    fn pop_to(&mut self, size: usize) {
        while self.open.len() > size {
            if let Some(top) = self.open.pop()
                && let Some(count) = self.open_count.get_mut(&top.name)
            {
                *count -= 1;
            }
        }
    }

    fn is_open(&self, name: &str) -> bool {
        self.open_count.get(name).is_some_and(|&c| c > 0)
    }

    fn depth(&self) -> usize {
        self.open.len() - 1
    }

    fn add(&mut self, mut node: Node) -> usize {
        let parent = self.current();
        node.parent = Some(parent);
        let index = self.nodes.len();
        self.nodes[parent].children.push(index);
        self.nodes.push(node);
        index
    }

    fn text(&mut self, raw: &str, decode: bool) {
        if raw.is_empty() {
            return;
        }
        let mut t = if decode {
            decode_character_references(raw)
        } else {
            raw.to_owned()
        };
        if t.contains('\0') {
            t = t.replace('\0', "\u{FFFD}");
        }
        // (Next to a text node: one text.)
        let current = self.current();
        if let Some(&last) = self.nodes[current].children.last()
            && self.nodes[last].kind == NodeKind::Text
        {
            self.nodes[last].text.push_str(&t);
            return;
        }
        self.add(Node {
            kind: NodeKind::Text,
            text: t,
            ..Node::default()
        });
    }

    /// The markup at `lt` read; the index after it, `None` when it is no markup (a `<` of the
    /// text).
    fn markup(&mut self, lt: usize) -> Option<usize> {
        let n = self.html.len();
        if lt + 1 >= n {
            return None;
        }
        let c = self.bytes[lt + 1];
        if c == b'!' {
            if self.html[lt..].starts_with("<!--") {
                return Some(
                    self.html[lt + 4..]
                        .find("-->")
                        .map_or(n, |e| lt + 4 + e + 3),
                );
            }
            if self.html[lt..].starts_with("<![CDATA[") {
                let end = self.html[lt + 9..].find("]]>").map(|e| lt + 9 + e);
                let stop = end.unwrap_or(n);
                let cdata = &self.html[lt + 9..stop];
                self.text(cdata, false);
                return Some(end.map_or(n, |e| e + 3));
            }
            let end = self.find_byte(b'>', lt + 2); // (a doctype, a bogus comment)
            return Some(end.map_or(n, |e| e + 1));
        }
        if c == b'?' {
            let end = self.find_byte(b'>', lt + 2);
            return Some(end.map_or(n, |e| e + 1));
        }
        if c == b'/' {
            if lt + 2 >= n || !is_name_start(self.bytes[lt + 2]) {
                return if lt + 2 < n {
                    Some(self.bogus_end(lt))
                } else {
                    None
                };
            }
            return Some(self.end_tag(lt));
        }
        if !is_name_start(c) {
            return None;
        }
        Some(self.start_tag(lt))
    }

    fn bogus_end(&mut self, lt: usize) -> usize {
        self.find_byte(b'>', lt + 2)
            .map_or(self.html.len(), |e| e + 1)
    }

    fn tag_name(&self, i: &mut usize) -> String {
        let start = *i;
        while *i < self.bytes.len()
            && !is_space(self.bytes[*i])
            && self.bytes[*i] != b'/'
            && self.bytes[*i] != b'>'
        {
            *i += 1;
        }
        to_lower(&self.html[start..*i])
    }

    fn end_tag(&mut self, lt: usize) -> usize {
        let mut i = lt + 2;
        let name = self.tag_name(&mut i);
        let Some(end) = self.find_byte(b'>', i) else {
            return self.html.len(); // (as a start tag's)
        };
        self.close(&name);
        end + 1
    }

    /// Reads the attributes from `i` up to the tag's `>`; the index after it, `None` when the tag
    /// never ends (an unclosed quote or no `>`).
    fn attributes(&mut self, mut i: usize, out: &mut Vec<Attribute>) -> Option<usize> {
        let n = self.bytes.len();
        loop {
            // (A `/` before `>` makes no element self-closing in HTML: void elements are void.)
            while i < n && (is_space(self.bytes[i]) || self.bytes[i] == b'/') {
                i += 1;
            }
            if i >= n {
                return None;
            }
            if self.bytes[i] == b'>' {
                return Some(i + 1);
            }
            let name_start = i;
            while i < n && !is_space(self.bytes[i]) && !matches!(self.bytes[i], b'/' | b'>' | b'=')
            {
                i += 1;
            }
            let name = to_lower(&self.html[name_start..i]);
            while i < n && is_space(self.bytes[i]) {
                i += 1;
            }
            let mut value = String::new();
            if i < n && self.bytes[i] == b'=' {
                i += 1;
                while i < n && is_space(self.bytes[i]) {
                    i += 1;
                }
                if i < n && (self.bytes[i] == b'"' || self.bytes[i] == b'\'') {
                    let quote = self.bytes[i];
                    let close = self.find_byte(quote, i + 1)?;
                    value = decode_character_references(&self.html[i + 1..close]);
                    i = close + 1;
                } else {
                    let start = i;
                    while i < n && !is_space(self.bytes[i]) && self.bytes[i] != b'>' {
                        i += 1;
                    }
                    value = decode_character_references(&self.html[start..i]);
                }
            }
            if !name.is_empty() && !out.iter().any(|a| a.name == name) {
                out.push(Attribute { name, value });
            }
        }
    }

    fn start_tag(&mut self, lt: usize) -> usize {
        let mut i = lt + 1;
        let name = self.tag_name(&mut i);
        let mut attributes = Vec::new();
        let Some(after) = self.attributes(i, &mut attributes) else {
            return self.html.len(); // (the end inside a tag: the tag is no more, as in browsers)
        };
        let element = Node {
            name: name.clone(),
            attributes,
            ..Node::default()
        };
        self.implicit_ends(&name);
        if is_void_element(&name) {
            if self.depth() < self.max_depth {
                self.add(element);
            }
            return after;
        }
        if let Some(escapable) = raw_text(&name) {
            // Up to the element's own end tag (case-insensitive), or the end of the text.
            let end_tag = format!("</{name}");
            let mut from = after;
            let end = loop {
                let Some(e) = find_ascii_case_insensitive(self.bytes, end_tag.as_bytes(), from)
                else {
                    break None;
                };
                let k = e + end_tag.len();
                if k >= self.bytes.len()
                    || is_space(self.bytes[k])
                    || self.bytes[k] == b'>'
                    || self.bytes[k] == b'/'
                {
                    break Some(e);
                }
                from = k;
            };
            let stop = end.unwrap_or(self.html.len());
            // (Past the depth: no element, and its text is dropped with it — a script's never
            // becomes text of the element around it.)
            if self.depth() < self.max_depth {
                let node = self.add(element);
                self.push(Some(node), &name);
                let raw = &self.html[after..stop];
                self.text(raw, escapable);
                let size = self.open.len() - 1;
                self.pop_to(size);
            }
            let Some(e) = end else {
                return self.html.len();
            };
            return self.find_byte(b'>', e).map_or(self.html.len(), |c| c + 1);
        }
        let node = if self.depth() < self.max_depth {
            Some(self.add(element))
        } else {
            None
        };
        self.push(node, &name);
        after
    }

    /// HTML's implicit ends before a start tag named `name`.
    fn implicit_ends(&mut self, name: &str) {
        if closes_paragraph(name) {
            self.close_if_in_scope("p", &["button", "table", "td", "th"]);
        }
        if name == "li" {
            self.close_if_in_scope("li", &["ul", "ol", "menu", "dir", "table"]);
        }
        if name == "dt" || name == "dd" {
            self.close_if_in_scope("dt", &["dl", "table"]);
            self.close_if_in_scope("dd", &["dl", "table"]);
        }
        if matches!(name, "tr" | "tbody" | "thead" | "tfoot") {
            self.close_if_in_scope("td", &["table"]);
            self.close_if_in_scope("th", &["table"]);
            self.close_if_in_scope("tr", &["table"]);
        }
        if matches!(name, "tbody" | "thead" | "tfoot") {
            self.close_if_in_scope("tbody", &["table"]);
            self.close_if_in_scope("thead", &["table"]);
            self.close_if_in_scope("tfoot", &["table"]);
        }
        if name == "td" || name == "th" {
            self.close_if_in_scope("td", &["tr", "table"]);
            self.close_if_in_scope("th", &["tr", "table"]);
        }
        if name == "option" {
            self.close_if_in_scope("option", &["select", "datalist"]);
        }
        if name.len() == 2 && name.starts_with('h') && matches!(name.as_bytes()[1], b'1'..=b'6') {
            for h in ["h1", "h2", "h3", "h4", "h5", "h6"] {
                if self.open.len() > 1 && self.open.last().is_some_and(|o| o.name == h) {
                    let size = self.open.len() - 1;
                    self.pop_to(size);
                }
            }
        }
    }

    /// Closes the open element `name` (and everything above it) when it is open below the nearest
    /// of `boundaries`.
    fn close_if_in_scope(&mut self, name: &str, boundaries: &[&str]) {
        if !self.is_open(name) {
            return; // (deep documents: no walk down a stack it is not in)
        }
        for k in (1..self.open.len()).rev() {
            let open = &self.open[k].name;
            if open == name {
                self.pop_to(k);
                return;
            }
            if boundaries.contains(&open.as_str()) {
                return;
            }
        }
    }

    /// An end tag: closes the innermost open element of that name and all above it; nothing when
    /// none is open.
    fn close(&mut self, name: &str) {
        if !self.is_open(name) {
            return;
        }
        for k in (1..self.open.len()).rev() {
            if self.open[k].name == name {
                self.pop_to(k);
                return;
            }
        }
    }

    /// The first `byte` at or after `from`, remembering where a byte is no more.
    fn find_byte(&mut self, byte: u8, from: usize) -> Option<usize> {
        if let Some(&known) = self.none_from.get(&byte)
            && from >= known
        {
            return None;
        }
        if from > self.bytes.len() {
            return None;
        }
        let at = self.bytes[from..]
            .iter()
            .position(|&b| b == byte)
            .map(|p| p + from);
        if at.is_none() {
            let entry = self.none_from.entry(byte).or_insert(from);
            *entry = (*entry).min(from);
        }
        at
    }
}

/// The first position of `needle` (ASCII, lower case) in `haystack` at or after `from`, comparing
/// ASCII letters without regard to case.
fn find_ascii_case_insensitive(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() || from > haystack.len() - needle.len() {
        return None;
    }
    (from..=haystack.len() - needle.len()).find(|&i| {
        haystack[i..i + needle.len()]
            .iter()
            .zip(needle)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
    })
}
