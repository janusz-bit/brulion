//! Coloured highlights (`highlight.h`, SYNTAX §11 "Coloured highlights"): next to `==text==`, the
//! HTML that Obsidian's Highlightr plugin writes — `<mark style="background: #FF5582A6;">text</mark>`,
//! `<mark class="hltr-red">text</mark>` — and a bare `<mark>text</mark>`. A colour is never passed
//! on as written: it is mapped to the nearest of a fixed palette ([`HighlightColor`]), so no CSS of
//! a note reaches the UI or an export.
//!
//! Positions are byte offsets (R5); the 512-character limit of a tag and the 80 of an `rgb()`
//! count UTF-16 units, as the C++ does. The flanking rules of `==` look at the neighbouring
//! `QChar`s like the C++: a character outside the BMP (an emoji) is a surrogate there, neither
//! space nor punctuation, and so here too.
//!
//! # Differences from the C++
//!
//! * [`set_highlight`] takes byte offsets; one inside a character is moved back to its start.

use brulion_util::strings::utf16_len;
use brulion_util::unicode::{eq_ignore_case, is_punct};
use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

use crate::lines::{char_at, mask_inline_code};
use crate::macros::strip_prefix_ignore_case;

/// The highlight palette (Highlightr's default colours). `Default` is `==text==` / a `<mark>`
/// without a colour: the theme's highlight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum HighlightColor {
    #[default]
    Default,
    Red,
    Orange,
    Yellow,
    Green,
    Cyan,
    Blue,
    Purple,
    Pink,
    Grey,
}

/// The number of [`HighlightColor`]s.
pub const HIGHLIGHT_COLOR_COUNT: usize = 10;

impl HighlightColor {
    /// Every colour, in order (`Default` first).
    pub const ALL: [HighlightColor; HIGHLIGHT_COLOR_COUNT] = [
        HighlightColor::Default,
        HighlightColor::Red,
        HighlightColor::Orange,
        HighlightColor::Yellow,
        HighlightColor::Green,
        HighlightColor::Cyan,
        HighlightColor::Blue,
        HighlightColor::Purple,
        HighlightColor::Pink,
        HighlightColor::Grey,
    ];
}

struct Entry {
    color: HighlightColor,
    name: &'static str,
    /// Highlightr's default (what Brulion writes).
    written: &'static str,
    /// What the app draws.
    tint: &'static str,
}

// Highlightr's default highlighters (its settings: Pink … Grey, "inline-css" style).
const ENTRIES: [Entry; HIGHLIGHT_COLOR_COUNT] = [
    Entry {
        color: HighlightColor::Default,
        name: "default",
        written: "",
        tint: "",
    },
    Entry {
        color: HighlightColor::Red,
        name: "red",
        written: "#FF5582A6",
        tint: "#5ce5484d",
    },
    Entry {
        color: HighlightColor::Orange,
        name: "orange",
        written: "#FFB86CA6",
        tint: "#5cf2913d",
    },
    Entry {
        color: HighlightColor::Yellow,
        name: "yellow",
        written: "#FFF3A3A6",
        tint: "#6bf2d23d",
    },
    Entry {
        color: HighlightColor::Green,
        name: "green",
        written: "#BBFABBA6",
        tint: "#5c46b85a",
    },
    Entry {
        color: HighlightColor::Cyan,
        name: "cyan",
        written: "#ABF7F7A6",
        tint: "#5c2fb8c4",
    },
    Entry {
        color: HighlightColor::Blue,
        name: "blue",
        written: "#ADCCFFA6",
        tint: "#5c4a8ff0",
    },
    Entry {
        color: HighlightColor::Purple,
        name: "purple",
        written: "#D2B3FFA6",
        tint: "#5c9b6cf0",
    },
    Entry {
        color: HighlightColor::Pink,
        name: "pink",
        written: "#FFB8EBA6",
        tint: "#5ce86fc0",
    },
    Entry {
        color: HighlightColor::Grey,
        name: "grey",
        written: "#CACFD9A6",
        tint: "#5c8a93a3",
    },
];

fn entry_of(color: HighlightColor) -> &'static Entry {
    &ENTRIES[color as usize]
}

/// "default", "red", "orange", "yellow", "green", "cyan", "blue", "purple", "pink", "grey".
pub fn highlight_color_name(color: HighlightColor) -> &'static str {
    entry_of(color).name
}

/// Inverse of [`highlight_color_name`] (case-insensitive; also "gray"); `None` for anything else.
pub fn parse_highlight_color_name(name: &str) -> Option<HighlightColor> {
    if eq_ignore_case(name, "gray") {
        return Some(HighlightColor::Grey);
    }
    ENTRIES
        .iter()
        .find(|e| eq_ignore_case(name, e.name))
        .map(|e| e.color)
}

/// The colour Brulion writes into the note (Highlightr's default, "#FF5582A6"); "" for Default.
pub fn highlight_written_color(color: HighlightColor) -> &'static str {
    entry_of(color).written
}

/// The colour the app draws a highlight with (a translucent "#AARRGGBB" that reads on light and
/// dark paper); "" for Default (the theme's own, `Palette::highlightBackground`).
pub fn highlight_tint(color: HighlightColor) -> &'static str {
    entry_of(color).tint
}

fn hex_value(c: u8) -> Option<u32> {
    (c as char).to_digit(16)
}

fn skip_blanks(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && (s[i] == b' ' || s[i] == b'\t') {
        i += 1;
    }
    i
}

/// CSS colour names a highlight may be given, by the palette colour they read as.
fn named_color(name: &str) -> Option<HighlightColor> {
    use HighlightColor::*;
    const NAMES: &[(&str, HighlightColor)] = &[
        ("red", Red),
        ("darkred", Red),
        ("crimson", Red),
        ("tomato", Red),
        ("salmon", Red),
        ("firebrick", Red),
        ("orange", Orange),
        ("darkorange", Orange),
        ("coral", Orange),
        ("peachpuff", Orange),
        ("yellow", Yellow),
        ("gold", Yellow),
        ("khaki", Yellow),
        ("lightyellow", Yellow),
        ("green", Green),
        ("lime", Green),
        ("lightgreen", Green),
        ("darkgreen", Green),
        ("limegreen", Green),
        ("palegreen", Green),
        ("olive", Green),
        ("seagreen", Green),
        ("cyan", Cyan),
        ("aqua", Cyan),
        ("teal", Cyan),
        ("turquoise", Cyan),
        ("lightcyan", Cyan),
        ("aquamarine", Cyan),
        ("blue", Blue),
        ("navy", Blue),
        ("lightblue", Blue),
        ("skyblue", Blue),
        ("royalblue", Blue),
        ("dodgerblue", Blue),
        ("purple", Purple),
        ("violet", Purple),
        ("indigo", Purple),
        ("lavender", Purple),
        ("plum", Purple),
        ("orchid", Purple),
        ("pink", Pink),
        ("hotpink", Pink),
        ("lightpink", Pink),
        ("magenta", Pink),
        ("fuchsia", Pink),
        ("deeppink", Pink),
        ("gray", Grey),
        ("grey", Grey),
        ("silver", Grey),
        ("lightgray", Grey),
        ("lightgrey", Grey),
        ("darkgray", Grey),
        ("darkgrey", Grey),
        ("gainsboro", Grey),
        ("black", Grey),
        ("white", Grey),
    ];
    NAMES
        .iter()
        .find(|(n, _)| eq_ignore_case(name, n))
        .map(|&(_, c)| c)
}

/// The palette colour nearest to `(r, g, b)` (0 … 255) by hue (grey when barely coloured).
fn nearest_color(r: f64, g: f64, b: f64) -> HighlightColor {
    let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let light = (max + min) / 2.0;
    let saturation = if delta <= 0.0 {
        0.0
    } else {
        delta / (1.0 - (2.0 * light - 1.0).abs())
    };
    if delta < 0.04 || saturation < 0.2 || light < 0.08 || light > 0.97 {
        return HighlightColor::Grey;
    }
    let mut hue = if max == r {
        60.0 * ((g - b) / delta % 6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    if hue < 0.0 {
        hue += 360.0;
    }
    if !(15.0..335.0).contains(&hue) {
        HighlightColor::Red
    } else if hue < 42.0 {
        HighlightColor::Orange
    } else if hue < 70.0 {
        HighlightColor::Yellow
    } else if hue < 165.0 {
        HighlightColor::Green
    } else if hue < 200.0 {
        HighlightColor::Cyan
    } else if hue < 255.0 {
        HighlightColor::Blue
    } else if hue < 290.0 {
        HighlightColor::Purple
    } else {
        HighlightColor::Pink
    }
}

/// A colour value starting at `i` of `v` (#hex, rgb()/rgba(), a name); `end` past it.
fn color_at(v: &str, i: usize, end: &mut usize) -> Option<HighlightColor> {
    let b = v.as_bytes();
    if b[i] == b'#' {
        let mut j = i + 1;
        while j < b.len() && hex_value(b[j]).is_some() {
            j += 1;
        }
        *end = j;
        let n = j - i - 1;
        if !matches!(n, 3 | 4 | 6 | 8) {
            return None;
        }
        // Highlightr's own colours (what Brulion writes) exactly, with or without their alpha.
        let hex = &v[i..j];
        for e in &ENTRIES {
            if !e.written.is_empty()
                && (hex.eq_ignore_ascii_case(e.written)
                    || hex.eq_ignore_ascii_case(&e.written[..7]))
            {
                return Some(e.color);
            }
        }
        let h = |k: usize| f64::from(hex_value(b[k]).unwrap_or(0));
        let (r, g, bl) = if n == 3 || n == 4 {
            (h(i + 1) * 17.0, h(i + 2) * 17.0, h(i + 3) * 17.0)
        } else {
            (
                h(i + 1) * 16.0 + h(i + 2),
                h(i + 3) * 16.0 + h(i + 4),
                h(i + 5) * 16.0 + h(i + 6),
            )
        };
        return Some(nearest_color(r, g, bl));
    }
    let mut j = i;
    while j < b.len() && (b[j].is_ascii_alphabetic() || b[j] == b'-') {
        j += 1;
    }
    *end = j.max(i + 1);
    let word = &v[i..j];
    if word.eq_ignore_ascii_case("rgb") || word.eq_ignore_ascii_case("rgba") {
        if j >= b.len() || b[j] != b'(' {
            return None;
        }
        let close = j + v[j..].find(')')?;
        if utf16_len(&v[j..close]) > 80 {
            return None;
        }
        *end = close + 1;
        let mut channels = [0.0f64; 3];
        let mut k = j + 1;
        for channel in &mut channels {
            while k < close && (b[k] == b' ' || b[k] == b'\t' || b[k] == b',') {
                k += 1;
            }
            let mut d = k;
            while d < close && (b[d].is_ascii_digit() || b[d] == b'.') {
                d += 1;
            }
            if d == k {
                return None;
            }
            let mut value: f64 = v[k..d].parse().ok()?;
            if d < close && b[d] == b'%' {
                value *= 2.55;
                d += 1;
            }
            *channel = value.clamp(0.0, 255.0);
            k = d;
        }
        return Some(nearest_color(channels[0], channels[1], channels[2]));
    }
    if word.is_empty() {
        None
    } else {
        named_color(word)
    }
}

/// The first colour of a CSS value (`linear-gradient(…, #FF5582A6 …)` too).
fn first_color(value: &str) -> Option<HighlightColor> {
    let b = value.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'#' || c.is_ascii_alphabetic() {
            let mut end = i + 1;
            if let Some(color) = color_at(value, i, &mut end) {
                return Some(color);
            }
            i = end;
        } else {
            i += 1;
        }
    }
    None
}

/// The palette colour nearest to a CSS declaration list (`style="…"`): the value of its
/// `background-color` or `background` (the first colour in it: #rgb, #rgba, #rrggbb, #rrggbbaa,
/// rgb()/rgba(), a CSS colour name) — Highlightr's own colours exactly, others by hue (grey when
/// barely coloured). Default when there is no colour.
pub fn highlight_color_from_style(style: &str) -> HighlightColor {
    // The last background declaration wins, as in CSS.
    let mut found = None;
    for decl in style.split(';') {
        let Some(colon) = decl.find(':') else {
            continue;
        };
        let property = decl[..colon].trim();
        if !eq_ignore_case(property, "background") && !eq_ignore_case(property, "background-color")
        {
            continue;
        }
        if let Some(color) = first_color(&decl[colon + 1..]) {
            found = Some(color);
        }
    }
    found.unwrap_or_default()
}

/// The colour of a `class` attribute: Highlightr's `hltr-<name>` classes; Default otherwise.
pub fn highlight_color_from_class(classes: &str) -> HighlightColor {
    classes
        .split(' ')
        .filter(|c| !c.is_empty())
        .filter_map(|c| strip_prefix_ignore_case(c, "hltr-"))
        .find_map(parse_highlight_color_name)
        .unwrap_or_default()
}

/// A `<mark …>` or `</mark>` tag (an HTML tag as CommonMark reads one, on one line, at most 512
/// UTF-16 units; tag name in any case; attributes quoted or not). Byte positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MarkTag {
    pub from: usize,
    pub to: usize,
    pub closing: bool,
    /// Opening tags: from the style, else the class.
    pub color: HighlightColor,
}

/// The byte offset `units` UTF-16 units after `at` (or the end; never inside a character: one
/// across the limit is left out).
fn after_units(text: &str, at: usize, units: usize) -> usize {
    let mut count = 0;
    for (k, c) in text[at..].char_indices() {
        count += c.len_utf16();
        if count > units {
            return at + k;
        }
    }
    text.len()
}

/// The mark tag that starts at byte `at` (`text[at]` is '<'), or `None`.
pub fn mark_tag_at(text: &str, at: usize) -> Option<MarkTag> {
    const MAX_TAG: usize = 512;
    if text.as_bytes().get(at) != Some(&b'<') {
        return None;
    }
    // Where the tag has to end. (A character across the limit cannot end it, so leaving it out
    // gives the C++'s result, which cuts it in half.)
    let s = &text[..after_units(text, at, MAX_TAG)];
    let b = s.as_bytes();
    let mut tag = MarkTag {
        from: at,
        ..MarkTag::default()
    };
    tag.closing = b.get(at + 1) == Some(&b'/');
    let mut i = if tag.closing { at + 2 } else { at + 1 };
    // "mark" in any case (U+212A, the Kelvin sign, folds to k as in the C++).
    let rest = strip_prefix_ignore_case(s.get(i..)?, "mark")?;
    i = s.len() - rest.len();
    if tag.closing {
        i = skip_blanks(b, i);
        if b.get(i) != Some(&b'>') {
            return None;
        }
        tag.to = i + 1;
        return Some(tag);
    }
    let mut style: Option<&str> = None;
    let mut classes: Option<&str> = None;
    loop {
        let ws_start = i;
        i = skip_blanks(b, i);
        if i >= b.len() {
            return None;
        }
        if b[i] == b'>' {
            break;
        }
        // An attribute needs a blank before it (`<markx>` is another tag); no self-closing mark.
        if i == ws_start || !(b[i].is_ascii_alphabetic() || b[i] == b'_' || b[i] == b':') {
            return None;
        }
        let name_from = i;
        while i < b.len()
            && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'_' | b'.' | b':' | b'-'))
        {
            i += 1;
        }
        let name = &s[name_from..i];
        let mut j = skip_blanks(b, i);
        if b.get(j) != Some(&b'=') {
            continue; // an attribute without a value
        }
        j = skip_blanks(b, j + 1);
        if j >= b.len() {
            return None;
        }
        let value;
        let quote = b[j];
        if quote == b'"' || quote == b'\'' {
            let mut k = j + 1;
            while k < b.len() && b[k] != quote && b[k] != b'\n' && b[k] != b'\r' {
                k += 1;
            }
            if b.get(k) != Some(&quote) {
                return None;
            }
            value = &s[j + 1..k];
            i = k + 1;
        } else {
            i = j;
            for c in s[j..].chars() {
                if c.is_whitespace() || "\"'=<>`".contains(c) {
                    break;
                }
                i += c.len_utf8();
            }
            if i == j {
                return None;
            }
            value = &s[j..i];
        }
        if style.is_none() && eq_ignore_case(name, "style") {
            style = Some(value);
        } else if classes.is_none() && eq_ignore_case(name, "class") {
            classes = Some(value);
        }
    }
    tag.to = i + 1;
    if let Some(style) = style {
        tag.color = highlight_color_from_style(style);
    }
    if tag.color == HighlightColor::Default
        && let Some(classes) = classes
    {
        tag.color = highlight_color_from_class(classes);
    }
    Some(tag)
}

/// An opening tag and the closing tag it pairs with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MarkPair {
    pub open: MarkTag,
    pub close: MarkTag,
}

/// The `<mark>` … `</mark>` pairs of inline Markdown, in order of their opening tags: each closing
/// tag closes the nearest open one (nesting allowed); unpaired tags are left out (shown as text).
/// `masked`: the text with code spans and comments blanked ([`mask_inline_code`]), so a tag in
/// code is none. Linear time.
pub fn find_mark_pairs(masked: &str) -> Vec<MarkPair> {
    let mut pairs = Vec::new();
    let mut open: Vec<MarkTag> = Vec::new();
    let mut i = 0;
    while let Some(found) = masked[i..].find('<') {
        i += found;
        let Some(tag) = mark_tag_at(masked, i) else {
            i += 1;
            continue;
        };
        if !tag.closing {
            open.push(tag);
        } else if let Some(o) = open.pop() {
            pairs.push(MarkPair {
                open: o,
                close: tag,
            });
        }
        i = tag.to;
    }
    pairs.sort_by_key(|p| p.open.from);
    pairs
}

/// The opening tag Brulion writes for `color`: `<mark style="background: #FF5582A6;">`
/// (Highlightr's form); "" for Default (which is written `==`).
pub fn mark_open_tag(color: HighlightColor) -> String {
    if color == HighlightColor::Default {
        return String::new();
    }
    format!(
        "<mark style=\"background: {};\">",
        highlight_written_color(color)
    )
}

/// One highlight of a text: `==…==` or a `<mark>` pair. Byte positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HighlightSpan {
    /// The opening marker.
    pub from: usize,
    /// After it.
    pub content_from: usize,
    /// The closing marker.
    pub content_to: usize,
    /// After it.
    pub to: usize,
    /// A `<mark>` pair (else `==`).
    pub html: bool,
    pub color: HighlightColor,
}

/// The `QChar` before byte `i` as the C++ sees it: a character outside the BMP is a surrogate,
/// which is neither space nor punctuation (`None` stands for it).
fn qchar_before(s: &str, i: usize) -> Option<char> {
    if i == 0 {
        return Some(' ');
    }
    s[..i].chars().next_back().filter(|&c| (c as u32) <= 0xFFFF)
}

fn qchar_at(s: &str, i: usize) -> Option<char> {
    if i >= s.len() {
        return Some(' ');
    }
    Some(char_at(s, i)).filter(|&c| (c as u32) <= 0xFFFF)
}

/// `QChar::isPunct() || QChar::isSymbol()`.
fn is_punct_or_symbol(c: Option<char>) -> bool {
    c.is_some_and(|c| is_punct(c) || c.general_category_group() == GeneralCategoryGroup::Symbol)
}

fn is_space(c: Option<char>) -> bool {
    c.is_some_and(char::is_whitespace)
}

/// A run of exactly two '=' at [i, i + 2) of `s`: (can it open, can it close) a highlight
/// (CommonMark's flanking rules, as the renderer applies them).
fn flanking(s: &str, i: usize) -> (bool, bool) {
    let prev = qchar_before(s, i);
    let next = qchar_at(s, i + 2);
    (
        !is_space(next)
            && (!is_punct_or_symbol(next) || is_space(prev) || is_punct_or_symbol(prev)),
        !is_space(prev)
            && (!is_punct_or_symbol(prev) || is_space(next) || is_punct_or_symbol(next)),
    )
}

/// Every highlight of inline Markdown `text` (`==` paired by the emphasis rules the renderer
/// uses, `<mark>` pairs by [`find_mark_pairs`]; not in code spans or comments), ordered by `from`.
pub fn find_highlights(text: &str) -> Vec<HighlightSpan> {
    let masked = mask_inline_code(text);
    let mb = masked.as_bytes();
    let mut out = Vec::new();
    let mut tags = Vec::new(); // of the `<mark>` pairs: no `==` inside them
    for p in find_mark_pairs(&masked) {
        out.push(HighlightSpan {
            from: p.open.from,
            content_from: p.open.to,
            content_to: p.close.from,
            to: p.close.to,
            html: true,
            color: p.open.color,
        });
        tags.push((p.open.from, p.open.to));
        tags.push((p.close.from, p.close.to));
    }
    // The tags never overlap: sorted, a cursor that only moves forward finds the one around `i`
    // (asked for in increasing order).
    tags.sort_unstable();
    let mut tag = 0;
    let mut in_tag = |i: usize| {
        while tag < tags.len() && tags[tag].1 <= i {
            tag += 1;
        }
        tag < tags.len() && tags[tag].0 <= i
    };
    // `==` runs (exactly two), outside mark tags.
    let mut openers: Vec<usize> = Vec::new();
    let mut next = masked.find('=');
    while let Some(i) = next {
        let mut j = i + 1;
        while j < mb.len() && mb[j] == b'=' {
            j += 1;
        }
        if j - i == 2 && !in_tag(i) && (i == 0 || mb[i - 1] != b'\\') {
            let (can_open, can_close) = flanking(&masked, i);
            if can_close && let Some(o) = openers.pop() {
                out.push(HighlightSpan {
                    from: o,
                    content_from: o + 2,
                    content_to: i,
                    to: i + 2,
                    html: false,
                    color: HighlightColor::Default,
                });
            } else if can_open {
                openers.push(i);
            }
        }
        next = masked[j..].find('=').map(|k| j + k);
    }
    out.sort_by_key(|s| s.from);
    out
}

/// The result of [`set_highlight`]: the new text and the selection to show (the highlighted
/// text), byte offsets.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HighlightEdit {
    pub text: String,
    pub from: usize,
    pub to: usize,
    pub changed: bool,
    /// Nothing changed because the selection cannot be highlighted: it spans several lines, cuts
    /// a highlight's marker, or the caret is inside a marker.
    pub refused: bool,
}

/// `text` with [from, to) wrapped in the markers of `color` (Default: `==`, or `<mark>` where
/// `==` would not pair there — after a letter before punctuation, "a==(b)=="), the wrapped text
/// selected.
fn wrapped(text: &str, from: usize, to: usize, color: HighlightColor) -> HighlightEdit {
    let content = &text[from..to];
    let build = |open: &str, close: &str| {
        let content_from = from + open.len();
        HighlightEdit {
            text: format!("{}{open}{content}{close}{}", &text[..from], &text[to..]),
            from: content_from,
            to: content_from + content.len(),
            changed: true,
            refused: false,
        }
    };
    if color != HighlightColor::Default {
        return build(&mark_open_tag(color), "</mark>");
    }
    let eq = build("==", "==");
    if find_highlights(&eq.text)
        .iter()
        .any(|s| !s.html && s.content_from == eq.from && s.content_to == eq.to)
    {
        return eq;
    }
    build("<mark>", "</mark>")
}

/// `i` clamped to `text` and moved back to the start of its character.
fn floor_boundary(text: &str, i: usize) -> usize {
    let mut i = i.min(text.len());
    while !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The editor's "Highlight…" (a pure edit of a block's text; [from, to) the selection, byte
/// offsets):
/// * a selection inside a highlight's text (or exactly covering one, markers included) changes
///   that highlight: `color` recolours it (Default: `==…==`, others `<mark style="…">…</mark>`),
///   `None` removes its markers;
/// * else, with a colour, the selection (without blanks at its ends; an empty one: the caret,
///   markers with nothing between) is wrapped, highlights wholly inside it unwrapped first; a
///   selection over several lines or one cutting a highlight's marker is refused (unchanged);
/// * `None` with no highlight around: unchanged.
///
/// The rest of the text stays byte for byte.
pub fn set_highlight(
    text: &str,
    from: usize,
    to: usize,
    color: Option<HighlightColor>,
) -> HighlightEdit {
    let mut from = floor_boundary(text, from);
    let mut to = floor_boundary(text, to);
    if from > to {
        std::mem::swap(&mut from, &mut to);
    }
    let spans = find_highlights(text);

    // The innermost highlight the selection is in (or exactly covers): the last one, `spans`
    // being ordered by `from`.
    let around = spans
        .iter()
        .rev()
        .find(|s| (from >= s.content_from && to <= s.content_to) || (from == s.from && to == s.to));
    if let Some(s) = around {
        if let Some(color) = color
            && s.color == color
            && (s.html || color == HighlightColor::Default)
        {
            return HighlightEdit {
                text: text.to_string(),
                from: s.content_from,
                to: s.content_to,
                changed: false,
                refused: false,
            };
        }
        // The markers removed, or replaced (recoloured); the text between them kept.
        let content = &text[s.content_from..s.content_to];
        let unwrapped = format!("{}{content}{}", &text[..s.from], &text[s.to..]);
        let Some(color) = color else {
            return HighlightEdit {
                text: unwrapped,
                from: s.from,
                to: s.from + content.len(),
                changed: true,
                refused: false,
            };
        };
        let mut edit = wrapped(&unwrapped, s.from, s.from + content.len(), color);
        edit.changed = edit.text != text;
        return edit;
    }
    let mut out = HighlightEdit {
        text: text.to_string(),
        from,
        to,
        changed: false,
        refused: false,
    };
    let Some(color) = color else {
        return out;
    };
    let selected = &text[from..to];
    if selected.contains('\n') || selected.contains('\r') {
        out.refused = true;
        return out;
    }
    while let Some(c) = text[from..to].chars().next()
        && c.is_whitespace()
    {
        from += c.len_utf8();
    }
    while let Some(c) = text[from..to].chars().next_back()
        && c.is_whitespace()
    {
        to -= c.len_utf8();
    }
    // A highlight cut by the selection, or a caret inside a marker: refused. Highlights inside
    // the selection lose their markers (one colour for the whole text).
    let mut markers = Vec::new();
    for s in &spans {
        let overlaps = s.from < to && from < s.to;
        let contained = s.from >= from && s.to <= to;
        if (from == to
            && ((from > s.from && from < s.content_from) || (from > s.content_to && from < s.to)))
            || (overlaps && !contained)
        {
            out.refused = true;
            return out;
        }
        if overlaps && contained {
            markers.push((s.from, s.content_from));
            markers.push((s.content_to, s.to));
        }
    }
    // The markers never overlap: removed from the last one back, the earlier positions hold.
    markers.sort_unstable();
    let mut base = text.to_string();
    for &(marker_from, marker_to) in markers.iter().rev() {
        base.replace_range(marker_from..marker_to, "");
        to -= marker_to - marker_from;
    }
    wrapped(&base, from, to, color)
}
