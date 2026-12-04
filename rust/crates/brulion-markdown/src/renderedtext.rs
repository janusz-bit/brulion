//! RenderedText (`renderedtext.h`): a block's rendered text as plain text with style runs instead
//! of HTML — what a view lays out and draws itself (docs/UI.md "Rendered text without rich
//! text"; the editor's items, Atrament's views).
//!
//! It is the InlineRenderer's output taken apart: [`rendered_text_from_html`] reads the
//! renderer's own HTML subset into
//! * `text` — what Qt's rich text shows: entities decoded, `<br/>` as '\n', white space collapsed
//!   as Qt's HTML import collapses it (a run of spaces is one, none at the start of a line) —
//!   U+00A0 stays;
//! * `elements` — every tag pair of the HTML (`<b>`, `<a href …>`, `<span style …>`, …) as a
//!   display range with its attributes, in document order with its nesting depth;
//! * `runs` — the same flattened: maximal ranges with one look (style bits, colours, the kind of
//!   background, the link, a page icon);
//! * `objects` — what is not text: a page's app icon (three no-break spaces reserved for it), a
//!   rule;
//! * `source` — display ↔ source mapping (from the anchors of a traced rendering): the verbatim
//!   text maps character by character, a construct (a link, a chip, an escape) as a whole;
//! * `spellings` — how the HTML wrote what is not its default spelling (`&nbsp;` for U+00A0, a
//!   collapsed space), so that [`runs_to_html`] gives the HTML back exactly.
//!
//! `runs_to_html(&rendered_text_from_html(html, &[])) == html` for everything the renderer
//! writes. `valid` is false for HTML that is not well formed (a `<mark>` pair across emphasis);
//! `drawable` is false for what a view does not draw (formulas with their own fonts, a rule,
//! preformatted text): such a block keeps the rich-text path.
//!
//! # Positions
//!
//! Every position is a **byte offset** (R5): display positions (`from`, `to`, `at`,
//! `display_from` …) into [`RenderedText::text`], HTML positions ([`HtmlSourceAnchor::html_from`]
//! …) into the HTML, source positions into the text given to the renderer. They always fall on
//! character boundaries — what a consumer slicing `text` (a layout's cursor, a selection) needs.
//! The C++ counts UTF-16 units of the same strings.
//!
//! # Differences from the C++
//!
//! * Byte offsets (above). A source segment is linear (character by character) when its display
//!   and source ranges have the same length in bytes. The renderer writes a space after a
//!   one-letter word as U+00A0 (one byte in the source, two shown): a verbatim stretch longer
//!   than its source by exactly its number of U+00A0s is split into linear segments and one
//!   segment per U+00A0, so it maps character by character as in the C++. (When the source also
//!   held a U+00A0 of its own, the stretch maps as a whole.)
//! * No lone surrogates: an entity can only stand for a whole character.

use std::borrow::Cow;

/// The tag of a [`RenderedElement`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RenderedTag {
    Bold,
    Italic,
    Strike,
    Code,
    Sup,
    Sub,
    #[default]
    Span,
    Anchor,
    Pre,
}

const TAG_NAMES: [(&str, RenderedTag); 9] = [
    ("b", RenderedTag::Bold),
    ("i", RenderedTag::Italic),
    ("s", RenderedTag::Strike),
    ("code", RenderedTag::Code),
    ("sup", RenderedTag::Sup),
    ("sub", RenderedTag::Sub),
    ("span", RenderedTag::Span),
    ("a", RenderedTag::Anchor),
    ("pre", RenderedTag::Pre),
];

impl RenderedTag {
    /// The HTML tag name ("b", "span" …).
    pub fn name(self) -> &'static str {
        TAG_NAMES
            .iter()
            .find(|(_, t)| *t == self)
            .map_or("span", |(n, _)| n)
    }

    fn from_name(name: &str) -> Option<RenderedTag> {
        TAG_NAMES.iter().find(|(n, _)| *n == name).map(|&(_, t)| t)
    }
}

/// One tag pair of the rendered HTML.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RenderedElement {
    pub tag: RenderedTag,
    /// Nesting level (0: outermost).
    pub depth: usize,
    /// Display range (bytes of `text`).
    pub from: usize,
    pub to: usize,
    /// Anchor: `href` (decoded).
    pub href: String,
    /// Anchor: `name` (an app icon: "brulion-icon:<name>").
    pub name: String,
    /// The `style` attribute as written ("" without one).
    pub style: String,
}

/// How a run's background is drawn (docs/UI.md "The block editor": RichTextPills' kinds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RenderedBackground {
    #[default]
    None,
    /// A chip or a tag: a span with its own text colour (radius = height / 2).
    Pill,
    /// Inline code, a highlight: a small radius.
    Box,
}

/// What a run is, for its colour (the palette's role).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RenderedRole {
    #[default]
    Text,
    Link,
    Muted,
    Chip,
    Tag,
    Code,
    Highlight,
    Icon,
}

/// One run of [`RenderedText::runs`]: `[from, to)` of the text with one look.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RenderedRun {
    pub from: usize,
    pub to: usize,
    /// [`RenderedRun::BOLD`] | [`RenderedRun::ITALIC`] | …
    pub style: u16,
    pub role: RenderedRole,
    pub background: RenderedBackground,
    /// CSS colour ("" = the text's own).
    pub foreground: String,
    /// CSS colour ("" = none).
    pub background_color: String,
    /// The innermost link ("" = none).
    pub href: String,
    /// A page's app icon drawn over this run ("" = none).
    pub icon: String,
    /// The innermost tinted element (index in `elements`): adjacent runs of one element are one
    /// shape.
    pub tint_element: Option<usize>,
}

impl RenderedRun {
    pub const BOLD: u16 = 1;
    pub const ITALIC: u16 = 2;
    pub const STRIKE: u16 = 4;
    /// Fixed pitch.
    pub const CODE: u16 = 8;
    pub const SUP: u16 = 16;
    pub const SUB: u16 = 32;
    pub const UNDERLINE: u16 = 64;
    pub const OVERLINE: u16 = 128;
    pub const SMALL_CAPS: u16 = 256;
    pub const SANS_SERIF: u16 = 512;
}

/// The kind of a [`RenderedObject`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RenderedObjectKind {
    #[default]
    Icon,
    Rule,
}

/// Something drawn instead of text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RenderedObject {
    pub kind: RenderedObjectKind,
    /// Display range it covers (Icon: its no-break spaces; Rule: empty).
    pub from: usize,
    pub to: usize,
    /// Icon: the icon's name.
    pub name: String,
    /// Icon: the link's colour.
    pub color: String,
}

/// A display range and the source range it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RenderedSourceSegment {
    pub display_from: usize,
    pub display_to: usize,
    pub source_from: usize,
    pub source_to: usize,
}

impl RenderedSourceSegment {
    /// Character by character (verbatim text); else the ranges map as wholes.
    pub fn linear(&self) -> bool {
        self.display_to - self.display_from == self.source_to - self.source_from
    }
}

/// The HTML of display range `[at, at + length)` when it is not the default spelling (`& < > "`
/// as entities, '\n' as `<br/>`, anything else as itself); `events` orders an empty one among the
/// tags at its position (the tags opened and closed before it).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RenderedSpelling {
    pub at: usize,
    pub length: usize,
    pub html: String,
    pub events: usize,
}

/// An HTML range of the renderer's output and the source range it shows (the renderer's traced
/// rendering); [`rendered_text_from_html`] turns them into [`RenderedText::source`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HtmlSourceAnchor {
    pub html_from: usize,
    pub html_to: usize,
    pub source_from: usize,
    pub source_to: usize,
}

/// Rendered HTML with the source ranges of its pieces. Pieces put together with
/// [`TracedHtml::append`] keep their anchors.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TracedHtml {
    pub html: String,
    pub anchors: Vec<HtmlSourceAnchor>,
}

impl TracedHtml {
    /// Markup without a source (a separator, a chip).
    pub fn append_markup(&mut self, markup: &str) {
        self.html.push_str(markup);
    }

    /// `other` after this, its source positions moved by `source_shift`.
    pub fn append(&mut self, other: &TracedHtml, source_shift: usize) {
        let base = self.html.len();
        self.html.push_str(&other.html);
        self.anchors
            .extend(other.anchors.iter().map(|a| HtmlSourceAnchor {
                html_from: a.html_from + base,
                html_to: a.html_to + base,
                source_from: a.source_from + source_shift,
                source_to: a.source_to + source_shift,
            }));
    }
}

/// The renderer's HTML as text, runs, objects, a source map and spellings (see the module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedText {
    pub text: String,
    pub elements: Vec<RenderedElement>,
    pub runs: Vec<RenderedRun>,
    pub objects: Vec<RenderedObject>,
    pub source: Vec<RenderedSourceSegment>,
    pub spellings: Vec<RenderedSpelling>,
    /// Per element: the attributes it was written with (bits: href 1, name 2, style 4), for
    /// [`runs_to_html`] (an empty `href=""` is not a missing one).
    pub attributes: Vec<u8>,
    pub valid: bool,
    pub drawable: bool,
}

impl Default for RenderedText {
    fn default() -> Self {
        RenderedText {
            text: String::new(),
            elements: Vec::new(),
            runs: Vec::new(),
            objects: Vec::new(),
            source: Vec::new(),
            spellings: Vec::new(),
            attributes: Vec::new(),
            valid: true,
            drawable: true,
        }
    }
}

impl RenderedText {
    /// The source position shown at display position `display` (0 … `text.len()`): in verbatim
    /// text the character's own, in a construct its start (its end at the construct's end);
    /// `None` without a source map.
    pub fn source_at(&self, display: usize) -> Option<usize> {
        let first = self.source.first()?;
        let mut best = first.source_from;
        for s in &self.source {
            if display < s.display_from {
                break;
            }
            if display >= s.display_to {
                best = s.source_to;
                continue;
            }
            if s.linear() {
                return Some(s.source_from + (display - s.display_from));
            }
            return Some(s.source_from);
        }
        Some(best)
    }

    /// The display position of source position `source` (the first segment showing it; a
    /// position inside a construct: its start); `None` without a source map.
    pub fn display_at(&self, source: usize) -> Option<usize> {
        if self.source.is_empty() {
            return None;
        }
        let mut best = None;
        for s in &self.source {
            if source >= s.source_from && source < s.source_to {
                return Some(if s.linear() {
                    s.display_from + (source - s.source_from)
                } else {
                    s.display_from
                });
            }
            if source == s.source_to {
                best = Some(s.display_to);
            } else if best.is_none() && source < s.source_from {
                best = Some(s.display_from);
            }
        }
        Some(best.unwrap_or(self.text.len()))
    }

    /// The display range showing source range `[from, to)`: verbatim text exactly, constructs as
    /// wholes; `None` when nothing shown covers it.
    pub fn display_range(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        let mut range: Option<(usize, usize)> = None;
        for s in &self.source {
            if (s.source_to <= from || s.source_from >= to)
                && !(from == to && s.source_from <= from && from < s.source_to)
            {
                continue;
            }
            let (mut da, mut db) = (s.display_from, s.display_to);
            if s.linear() {
                da = s.display_from + from.saturating_sub(s.source_from);
                db = (s.display_from + s.source_to.min(to)).saturating_sub(s.source_from);
                db = db.max(da);
            }
            range = Some(match range {
                None => (da, db),
                Some((a, b)) => (a.min(da), b.max(db)),
            });
        }
        range
    }

    /// The run at display position `display`.
    pub fn run_at(&self, display: usize) -> Option<&RenderedRun> {
        let k = self.runs.partition_point(|r| r.from <= display);
        let r = self.runs.get(k.checked_sub(1)?)?;
        (display < r.to).then_some(r)
    }
}

const HREF_ATTRIBUTE: u8 = 1;
const NAME_ATTRIBUTE: u8 = 2;
const STYLE_ATTRIBUTE: u8 = 4;
const ICON_PREFIX: &str = "brulion-icon:";

/// The default spelling of a character (`in_pre`: inside `<pre>`, where a line break is itself).
fn default_html(c: char, in_pre: bool) -> Cow<'static, str> {
    match c {
        '&' => Cow::Borrowed("&amp;"),
        '<' => Cow::Borrowed("&lt;"),
        '>' => Cow::Borrowed("&gt;"),
        '"' => Cow::Borrowed("&quot;"),
        '\n' if !in_pre => Cow::Borrowed("<br/>"),
        c => Cow::Owned(c.to_string()),
    }
}

/// `written` is the default spelling of `chars`.
fn is_default_spelling(chars: &str, written: &str, in_pre: bool) -> bool {
    let mut rest = written;
    for c in chars.chars() {
        let expected: &str = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\n' if !in_pre => "<br/>",
            _ => {
                let mut buf = [0u8; 4];
                let s = c.encode_utf8(&mut buf);
                match rest.strip_prefix(&*s) {
                    Some(r) => {
                        rest = r;
                        continue;
                    }
                    None => return false,
                }
            }
        };
        match rest.strip_prefix(expected) {
            Some(r) => rest = r,
            None => return false,
        }
    }
    rest.is_empty()
}

/// `QString::toHtmlEscaped`.
fn html_escaped(s: &str) -> Cow<'_, str> {
    if !s.contains(['&', '<', '>', '"']) {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

/// `QString::toUInt(&ok, radix)`: blanks around the number, an optional `+` and (in hex) an
/// optional `0x` prefix; `None` when it is no number or does not fit.
fn qt_to_uint(s: &str, radix: u32) -> Option<u32> {
    let s = s.trim();
    let s = s.strip_prefix('+').unwrap_or(s);
    let digits = if radix == 16 {
        s.strip_prefix("0x")
            .or_else(|| s.strip_prefix("0X"))
            .unwrap_or(s)
    } else {
        s
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    u32::from_str_radix(digits, radix).ok()
}

/// The character an entity at byte `at` of `html` shows and the end past its ';'.
fn entity_at(html: &str, at: usize) -> Option<(char, usize)> {
    let window = &html.as_bytes()[at..html.len().min(at + 12)];
    let semicolon = window.iter().position(|&c| c == b';')?;
    if semicolon < 2 {
        return None;
    }
    let name = &html[at + 1..at + semicolon];
    let c = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{A0}',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => qt_to_uint(hex, 16),
                None => qt_to_uint(number, 10),
            }?;
            if code == 0 {
                return None;
            }
            char::from_u32(code)?
        }
    };
    Some((c, at + semicolon + 1))
}

fn decode_attribute(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw.as_bytes()[i] == b'&'
            && let Some((c, end)) = entity_at(raw, i)
        {
            out.push(c);
            i = end;
            continue;
        }
        let c = raw[i..].chars().next().unwrap_or('\0');
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// Qt's rich text collapses white space (any but the no-break space) like HTML.
fn collapsible(c: char) -> bool {
    c.is_whitespace() && c != '\u{A0}'
}

/// One CSS declaration list as the renderer writes it (`prop:value;prop:value`).
#[derive(Debug, Clone, Default)]
struct Css {
    color: String,
    background: String,
    decoration_none: bool,
    underline: bool,
    overline: bool,
    monospace: bool,
    sans_serif: bool,
    small_caps: bool,
    /// A declaration a view does not draw.
    unknown: bool,
}

fn parse_css(style: &str) -> Css {
    let mut css = Css::default();
    for decl in style.split(';').filter(|d| !d.is_empty()) {
        let Some(colon) = decl.find(':') else {
            css.unknown = true;
            continue;
        };
        let prop = decl[..colon].trim();
        let value = decl[colon + 1..].trim();
        match prop {
            "color" => css.color = value.to_string(),
            "background-color" => css.background = value.to_string(),
            "text-decoration" => {
                css.decoration_none = value == "none";
                css.underline = value == "underline";
                css.overline = value == "overline";
                if !css.decoration_none && !css.underline && !css.overline {
                    css.unknown = true;
                }
            }
            "font-family" => {
                css.monospace = value == "monospace";
                css.sans_serif = value == "sans-serif";
                if !css.monospace && !css.sans_serif {
                    css.unknown = true;
                }
            }
            "font-variant" if value == "small-caps" => css.small_caps = true,
            _ => css.unknown = true,
        }
    }
    css
}

struct Reader<'a> {
    html: &'a str,
    anchors: &'a [HtmlSourceAnchor],
    /// Per HTML byte (and its end): the display position there.
    display_at: Vec<usize>,
    out: RenderedText,
    stack: Vec<usize>,
    attributes: Vec<u8>,
    events: usize,
    pre: usize,
    line_start: bool,
    last_space: bool,
}

impl<'a> Reader<'a> {
    fn new(html: &'a str, anchors: &'a [HtmlSourceAnchor]) -> Self {
        Reader {
            html,
            anchors,
            display_at: if anchors.is_empty() {
                Vec::new()
            } else {
                vec![0; html.len() + 1]
            },
            out: RenderedText::default(),
            stack: Vec::new(),
            attributes: Vec::new(),
            events: 0,
            pre: 0,
            line_start: true,
            last_space: false,
        }
    }

    fn read(mut self) -> RenderedText {
        let html = self.html;
        let n = html.len();
        let mut i = 0;
        while i < n {
            self.mark(i);
            let c = html[i..].chars().next().unwrap_or('\0');
            if c == '<' {
                let Some(end) = self.tag_end(i) else {
                    self.out.valid = false;
                    self.characters("<", "<");
                    i += 1;
                    continue;
                };
                self.tag(&html[i + 1..end], &html[i..=end]);
                self.mark_range(i + 1, end + 1);
                i = end + 1;
                continue;
            }
            if c == '&'
                && let Some((e, end)) = entity_at(html, i)
            {
                let mut buf = [0u8; 4];
                self.characters(e.encode_utf8(&mut buf), &html[i..end]);
                self.mark_range(i + 1, end);
                i = end;
                continue;
            }
            let len = c.len_utf8();
            self.characters(&html[i..i + len], &html[i..i + len]);
            self.mark_range(i + 1, i + len);
            i += len;
        }
        self.mark(n);
        if !self.stack.is_empty() {
            self.out.valid = false;
        }
        let end = self.out.text.len();
        for &k in &self.stack {
            self.out.elements[k].to = end;
        }
        self.finish();
        self.out
    }

    fn mark(&mut self, at: usize) {
        if !self.display_at.is_empty() {
            self.display_at[at] = self.out.text.len();
        }
    }

    /// Offsets inside a tag, an entity or a character: the display position before it.
    fn mark_range(&mut self, from: usize, to: usize) {
        if self.display_at.is_empty() || from >= to {
            return;
        }
        let before = self.display_at[from - 1];
        self.display_at[from..to].fill(before);
    }

    /// The '>' of the tag starting at `at` (quotes respected), `None` when there is none.
    fn tag_end(&self, at: usize) -> Option<usize> {
        let mut quoted = false;
        for (k, &t) in self.html.as_bytes().iter().enumerate().skip(at + 1) {
            if quoted {
                if t == b'"' {
                    quoted = false;
                }
            } else if t == b'"' {
                quoted = true;
            } else if t == b'>' {
                return Some(k);
            } else if t == b'<' {
                return None;
            }
        }
        None
    }

    fn spell(&mut self, at: usize, length: usize, html: &str) {
        // Empty spellings of one place and moment are one.
        if length == 0
            && let Some(last) = self.out.spellings.last_mut()
            && last.length == 0
            && last.at == at
            && last.events == self.events
        {
            last.html.push_str(html);
            return;
        }
        self.out.spellings.push(RenderedSpelling {
            at,
            length,
            html: html.to_string(),
            events: self.events,
        });
    }

    fn characters(&mut self, chars: &str, written: &str) {
        let at = self.out.text.len();
        let mut it = chars.chars();
        if self.pre == 0
            && let (Some(c), None) = (it.next(), it.next())
            && collapsible(c)
        {
            if self.line_start || self.last_space {
                self.spell(at, 0, written);
                return;
            }
            self.out.text.push(' ');
            if written != " " {
                self.spell(at, 1, written);
            }
            self.last_space = true;
            return;
        }
        self.out.text.push_str(chars);
        if !is_default_spelling(chars, written, self.pre > 0) {
            self.spell(at, chars.len(), written);
        }
        self.last_space = false;
        self.line_start = false;
    }

    fn tag(&mut self, inner: &str, written: &str) {
        if inner == "br/" {
            self.out.text.push('\n');
            if self.pre > 0 {
                self.spell(self.out.text.len() - 1, 1, written);
            }
            self.line_start = true;
            self.last_space = false;
            return;
        }
        if inner == "hr/" {
            let at = self.out.text.len();
            self.out.objects.push(RenderedObject {
                kind: RenderedObjectKind::Rule,
                from: at,
                to: at,
                ..RenderedObject::default()
            });
            self.spell(at, 0, written);
            self.out.drawable = false;
            self.line_start = true;
            self.last_space = false;
            return;
        }
        if let Some(name) = inner.strip_prefix('/') {
            let t = RenderedTag::from_name(name);
            match (t, self.stack.last()) {
                (Some(t), Some(&top)) if self.out.elements[top].tag == t => {
                    self.stack.pop();
                    let e = &mut self.out.elements[top];
                    e.to = self.out.text.len();
                    if e.tag == RenderedTag::Pre {
                        self.pre -= 1;
                    }
                    self.events += 1;
                }
                _ => {
                    self.out.valid = false;
                    self.spell(self.out.text.len(), 0, written);
                }
            }
            return;
        }
        let space = inner.find(' ');
        let Some(t) = RenderedTag::from_name(&inner[..space.unwrap_or(inner.len())]) else {
            self.out.valid = false;
            self.spell(self.out.text.len(), 0, written);
            return;
        };
        let at = self.out.text.len();
        let mut e = RenderedElement {
            tag: t,
            depth: self.stack.len(),
            from: at,
            to: at,
            ..RenderedElement::default()
        };
        let mut attributes = 0u8;
        let ib = inner.as_bytes();
        let mut k = space.unwrap_or(inner.len());
        while k < inner.len() {
            // ` key="value"`, in the order href, name, style.
            if ib[k] != b' ' {
                self.out.valid = false;
                break;
            }
            let Some(eq) = inner[k + 1..].find("=\"").map(|p| k + 1 + p) else {
                self.out.valid = false;
                break;
            };
            let Some(close) = inner[eq + 2..].find('"').map(|p| eq + 2 + p) else {
                self.out.valid = false;
                break;
            };
            let key = &inner[k + 1..eq];
            let raw = &inner[eq + 2..close];
            let bit = match key {
                "href" => HREF_ATTRIBUTE,
                "name" => NAME_ATTRIBUTE,
                "style" => STYLE_ATTRIBUTE,
                _ => 0,
            };
            if bit == 0 || attributes >= bit {
                self.out.valid = false;
            }
            attributes |= bit;
            if bit == STYLE_ATTRIBUTE {
                e.style = raw.to_string();
            } else if bit != 0 {
                let value = decode_attribute(raw);
                if html_escaped(&value) != raw {
                    self.out.valid = false;
                }
                if bit == HREF_ATTRIBUTE {
                    e.href = value;
                } else {
                    e.name = value;
                }
            }
            k = close + 1;
        }
        let allowed = if e.tag == RenderedTag::Anchor { 7 } else { 4 };
        if attributes != attributes & allowed {
            self.out.valid = false;
        }
        self.attributes.push(attributes);
        if e.tag == RenderedTag::Pre {
            self.pre += 1;
            self.out.drawable = false;
        }
        self.stack.push(self.out.elements.len());
        self.out.elements.push(e);
        self.events += 1;
    }

    fn finish(&mut self) {
        self.flatten();
        if !self.out.valid {
            self.out.drawable = false;
        }
        // An element's attributes: kept for runs_to_html() (href="" differs from none).
        self.out.attributes = std::mem::take(&mut self.attributes);
        if self.anchors.is_empty() {
            return;
        }
        for a in self.anchors {
            if a.html_to > self.html.len() || a.html_from >= a.html_to {
                continue;
            }
            let from = self.display_at[a.html_from];
            let to = self.display_at[a.html_to];
            if to > from {
                push_segments(&mut self.out.source, &self.out.text, from, to, a);
            }
        }
        self.out.source.sort_by_key(|s| s.display_from);
    }

    fn flatten(&mut self) {
        let els = &self.out.elements;
        let csses: Vec<Css> = els.iter().map(|e| parse_css(&e.style)).collect();
        let mut bounds = Vec::with_capacity(els.len() * 2 + 2);
        bounds.push(0);
        bounds.push(self.out.text.len());
        for (e, css) in els.iter().zip(&csses) {
            bounds.push(e.from);
            bounds.push(e.to);
            if e.tag == RenderedTag::Anchor
                && let Some(icon) = e.name.strip_prefix(ICON_PREFIX)
            {
                self.out.objects.push(RenderedObject {
                    kind: RenderedObjectKind::Icon,
                    from: e.from,
                    to: e.to,
                    name: icon.to_string(),
                    color: css.color.clone(),
                });
            }
        }
        bounds.sort_unstable();
        bounds.dedup();
        self.out.objects.sort_by_key(|o| o.from);
        let mut drawable = self.out.drawable;
        let mut runs: Vec<RenderedRun> = Vec::new();
        let mut active: Vec<usize> = Vec::new(); // in nesting order
        let mut next = 0; // the next element (pre-order) not yet opened
        for w in bounds.windows(2) {
            let (from, to) = (w[0], w[1]);
            active.retain(|&k| els[k].to > from);
            while next < els.len() && els[next].from <= from {
                if els[next].to > from {
                    active.push(next);
                }
                next += 1;
            }
            let mut run = RenderedRun {
                from,
                to,
                ..RenderedRun::default()
            };
            let mut foreground = false;
            for &k in &active {
                let e = &els[k];
                let css = &csses[k];
                if css.unknown || css.overline || css.monospace || css.sans_serif || css.small_caps
                {
                    drawable = false;
                }
                match e.tag {
                    RenderedTag::Bold => run.style |= RenderedRun::BOLD,
                    RenderedTag::Italic => run.style |= RenderedRun::ITALIC,
                    RenderedTag::Strike => run.style |= RenderedRun::STRIKE,
                    RenderedTag::Code => run.style |= RenderedRun::CODE,
                    RenderedTag::Sup => run.style |= RenderedRun::SUP,
                    RenderedTag::Sub => run.style |= RenderedRun::SUB,
                    RenderedTag::Anchor => {
                        run.href.clone_from(&e.href);
                        if let Some(icon) = e.name.strip_prefix(ICON_PREFIX) {
                            run.icon = icon.to_string();
                        }
                    }
                    RenderedTag::Span | RenderedTag::Pre => {}
                }
                if css.underline {
                    run.style |= RenderedRun::UNDERLINE;
                }
                if css.overline {
                    run.style |= RenderedRun::OVERLINE;
                }
                if css.monospace {
                    run.style |= RenderedRun::CODE;
                }
                if css.sans_serif {
                    run.style |= RenderedRun::SANS_SERIF;
                }
                if css.small_caps {
                    run.style |= RenderedRun::SMALL_CAPS;
                }
                if !css.color.is_empty() {
                    run.foreground.clone_from(&css.color);
                    foreground = true;
                }
                if !css.background.is_empty() {
                    run.background_color.clone_from(&css.background);
                    run.tint_element = Some(k);
                }
            }
            if !run.background_color.is_empty() {
                // RichTextPills' rule: a chip or a tag has its own text colour, inline code is
                // fixed-pitch, a highlight keeps the text's colour.
                let code = run.style & RenderedRun::CODE != 0;
                run.background = if !code && foreground {
                    RenderedBackground::Pill
                } else {
                    RenderedBackground::Box
                };
            }
            run.role = if !run.icon.is_empty() {
                RenderedRole::Icon
            } else if run.background == RenderedBackground::Pill {
                if run.href.starts_with("tag:") {
                    RenderedRole::Tag
                } else {
                    RenderedRole::Chip
                }
            } else if run.style & RenderedRun::CODE != 0 {
                RenderedRole::Code
            } else if run.background == RenderedBackground::Box {
                RenderedRole::Highlight
            } else if !run.href.is_empty() {
                RenderedRole::Link
            } else if foreground {
                RenderedRole::Muted
            } else {
                RenderedRole::Text
            };
            // Neighbours with one look are one run.
            if let Some(last) = runs.last_mut()
                && last.to == run.from
                && same_look(last, &run)
            {
                last.to = run.to;
                continue;
            }
            runs.push(run);
        }
        self.out.drawable = drawable;
        self.out.runs = runs;
    }
}

/// The runs look the same (all but their ranges equal).
fn same_look(a: &RenderedRun, b: &RenderedRun) -> bool {
    a.style == b.style
        && a.role == b.role
        && a.background == b.background
        && a.foreground == b.foreground
        && a.background_color == b.background_color
        && a.href == b.href
        && a.icon == b.icon
        && a.tint_element == b.tint_element
}

/// The source segments of display range `[from, to)` shown by anchor `a` (see the module docs:
/// a verbatim stretch with no-break spaces for spaces is split).
fn push_segments(
    source: &mut Vec<RenderedSourceSegment>,
    text: &str,
    from: usize,
    to: usize,
    a: &HtmlSourceAnchor,
) {
    let whole = RenderedSourceSegment {
        display_from: from,
        display_to: to,
        source_from: a.source_from,
        source_to: a.source_to,
    };
    let (shown, written) = (to - from, a.source_to.saturating_sub(a.source_from));
    let nbsp = text[from..to].matches('\u{A0}').count();
    if shown <= written || nbsp == 0 || shown - written != nbsp {
        source.push(whole);
        return;
    }
    let mut display = from;
    let mut src = a.source_from;
    let mut stretch = (from, src); // the linear stretch being collected
    for (k, c) in text[from..to].char_indices() {
        let at = from + k;
        if c != '\u{A0}' {
            display = at + c.len_utf8();
            src += c.len_utf8();
            continue;
        }
        if at > stretch.0 {
            source.push(RenderedSourceSegment {
                display_from: stretch.0,
                display_to: at,
                source_from: stretch.1,
                source_to: src,
            });
        }
        source.push(RenderedSourceSegment {
            display_from: at,
            display_to: at + 2,
            source_from: src,
            source_to: src + 1,
        });
        display = at + 2;
        src += 1;
        stretch = (display, src);
    }
    if display > stretch.0 {
        source.push(RenderedSourceSegment {
            display_from: stretch.0,
            display_to: display,
            source_from: stretch.1,
            source_to: src,
        });
    }
}

/// The renderer's HTML read into a [`RenderedText`] (see the module docs); `anchors` (from a
/// traced render) give the source map.
pub fn rendered_text_from_html(html: &str, anchors: &[HtmlSourceAnchor]) -> RenderedText {
    Reader::new(html, anchors).read()
}

struct Writer<'t> {
    t: &'t RenderedText,
    out: String,
    pos: usize,
    events: usize,
    sp: usize,
    pre: usize,
    stack: Vec<usize>,
}

impl Writer<'_> {
    fn flush(&mut self) {
        while let Some(s) = self.t.spellings.get(self.sp)
            && s.length == 0
            && s.at == self.pos
            && s.events == self.events
        {
            self.out.push_str(&s.html);
            self.sp += 1;
        }
    }

    fn emit_to(&mut self, target: usize) {
        let text = &self.t.text;
        let target = target.min(text.len());
        while self.pos < target {
            self.flush();
            if let Some(s) = self.t.spellings.get(self.sp)
                && s.at == self.pos
                && s.length > 0
            {
                self.out.push_str(&s.html);
                self.pos += s.length;
                self.sp += 1;
                // (Never inside a character for a RenderedText this module made.)
                while !text.is_char_boundary(self.pos.min(text.len())) {
                    self.pos += 1;
                }
                continue;
            }
            let c = text[self.pos..].chars().next().unwrap_or('\0');
            self.out.push_str(&default_html(c, self.pre > 0));
            self.pos += c.len_utf8();
        }
        self.flush();
    }

    fn close(&mut self) {
        let Some(&k) = self.stack.last() else {
            return;
        };
        let e = &self.t.elements[k];
        self.emit_to(e.to);
        self.out.push_str("</");
        self.out.push_str(e.tag.name());
        self.out.push('>');
        if e.tag == RenderedTag::Pre {
            self.pre = self.pre.saturating_sub(1);
        }
        self.events += 1;
        self.stack.pop();
        self.flush();
    }
}

/// The HTML `t` was read from (exactly, for valid text).
pub fn runs_to_html(t: &RenderedText) -> String {
    let mut w = Writer {
        t,
        out: String::with_capacity(t.text.len() * 2 + t.elements.len() * 24),
        pos: 0,
        events: 0,
        sp: 0,
        pre: 0,
        stack: Vec::new(),
    };
    for (k, e) in t.elements.iter().enumerate() {
        while w.stack.len() > e.depth {
            w.close();
        }
        w.emit_to(e.from);
        let attributes = t.attributes.get(k).copied().unwrap_or(
            (if e.href.is_empty() { 0 } else { HREF_ATTRIBUTE })
                | (if e.name.is_empty() { 0 } else { NAME_ATTRIBUTE })
                | (if e.style.is_empty() {
                    0
                } else {
                    STYLE_ATTRIBUTE
                }),
        );
        w.out.push('<');
        w.out.push_str(e.tag.name());
        if attributes & HREF_ATTRIBUTE != 0 {
            w.out.push_str(" href=\"");
            w.out.push_str(&html_escaped(&e.href));
            w.out.push('"');
        }
        if attributes & NAME_ATTRIBUTE != 0 {
            w.out.push_str(" name=\"");
            w.out.push_str(&html_escaped(&e.name));
            w.out.push('"');
        }
        if attributes & STYLE_ATTRIBUTE != 0 {
            w.out.push_str(" style=\"");
            w.out.push_str(&e.style);
            w.out.push('"');
        }
        w.out.push('>');
        if e.tag == RenderedTag::Pre {
            w.pre += 1;
        }
        w.events += 1;
        w.stack.push(k);
        w.flush();
    }
    while !w.stack.is_empty() {
        w.close();
    }
    w.emit_to(t.text.len());
    while let Some(s) = t.spellings.get(w.sp) {
        w.out.push_str(&s.html);
        w.sp += 1;
    }
    w.out
}
