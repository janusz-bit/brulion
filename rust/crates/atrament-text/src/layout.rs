//! A paragraph shaped and wrapped (`text/textlayout.cpp`, docs/ATRAMENT.md "Text"), and every
//! question an editor asks of it. Positions are logical pixels from the layout's top-left corner;
//! offsets are UTF-8 byte offsets of the paragraph's text (docs/RUST.md R5).
//!
//! Shaping: the text is split into runs of one face — the requested face where it has the
//! character, else the fallback (`FontCollection::face_for`), whole grapheme clusters at a time —
//! and each run is shaped by HarfRust (script and direction guessed per run: left to right for
//! now, bidirectional text later; language from the run). The whole paragraph is shaped once;
//! wrapping at another width reuses the shaping (a ligature or kerning across a line break stays
//! as shaped, as in GPUI).
//!
//! Wrapping: lines end at mandatory breaks and, past the wrap width, at the last allowed break
//! (`segmentation`) that fits; spaces at a line's end hang (they do not count for its width); a
//! word longer than the width breaks at a grapheme boundary. A paragraph ending with a line break
//! has an empty last line (where a caret goes after Enter).
//!
//! Lines are as tall as `line_height` (logical px) when it is set, else as the tallest run's
//! ascent + descent + line gap; the baseline sits so that the extra height is shared above and
//! below (CSS's half-leading).
//!
//! A run's baseline shift (`FontRun::baseline_shift`: a superscript, a subscript) moves its
//! glyphs up or down from the line's baseline and its ascent and descent with them.
//!
//! Alignment (`ParagraphStyle::align`): each line is placed in the paragraph's box — at its left,
//! in its middle or at its right (`TextLine::x`) — and every position the layout gives is the
//! placed one. The box is `align_width` wide, else the wrap width, else as wide as the widest
//! line.
//!
//! At most so many lines (`max_lines`; CSS's `line-clamp`): the lines after them are left out and
//! the last one shown ends with an ellipsis ("…", in the font of the text before it) where text
//! was left out, shortened by whole graphemes until the ellipsis fits the wrap width (spaces
//! before it dropped). Its `next` is the text's end; `truncated()` says it happened.
//!
//! Inline boxes (an icon, a checkbox in a line): a run with `inline_box` is laid out as one box of
//! that size instead of glyphs — its text (U+FFFC, or no-break spaces reserved for it) keeps its
//! offsets but is never drawn. The line reserves the box's width, and its ascent and descent count
//! for the line's as a font's do; the box wraps as one unit; its offsets inside are no caret
//! stops. Where it ended up: `inline_boxes()`.
//!
//! A run whose length ends inside a character's bytes ends after that character.

use std::str::FromStr;
use std::sync::Arc;

use atrament_base::{Point, Rect, Size, TextRange};
use harfrust::{
    Buffer, BufferFlags, ClusterLevel, Direction, Feature, Language, Script, ShapeOptions,
    ShapePlan, ShaperFont,
};

use crate::fonts::{FaceId, FontCollection, NO_FACE, PlanKey};
use crate::segmentation::{
    BreakKind, grapheme_boundaries, line_breaks_with, next_grapheme_boundary,
    previous_grapheme_boundary,
};
use crate::unicode::{self, GeneralCategory, char_at, char_before};

/// Two widths this close are equal: a layout at its own min- or max-content width wraps the same.
const WIDTH_EPSILON: f32 = 1e-3;
/// A tab is as wide as four spaces (no tab stops yet).
const TAB_SPACES: f32 = 4.0;

/// Where a paragraph's lines sit in its box (`ParagraphStyle::align`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// The size of an inline box (logical px).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InlineBox {
    pub width: f32,
    /// Above the baseline.
    pub ascent: f32,
    /// Below it.
    pub descent: f32,
}

/// A run of one font over the paragraph's text, in order; their lengths add up to the text's.
#[derive(Clone, Debug, PartialEq)]
pub struct FontRun {
    /// UTF-8 bytes.
    pub length: usize,
    pub face: FaceId,
    /// Logical px.
    pub font_size: f32,
    /// Free for the caller (an index into its style runs): every glyph carries it.
    pub style_index: u32,
    /// OpenType features as HarfBuzz parses them ("tnum", "-liga", "ss01=1"), separated by commas
    /// or spaces; empty for defaults.
    pub features: String,
    /// The text's language as a BCP 47 tag ("pl", "en-GB") for language-specific forms; empty
    /// for none (never the process's locale, so layouts are the same everywhere).
    pub language: String,
    /// The run is one inline box of this size; its face and size still give the metrics of an
    /// empty line and the break width.
    pub inline_box: Option<InlineBox>,
    /// Raises the run's glyphs above the line's baseline by this many logical px (negative:
    /// lowers them) — a superscript, a subscript.
    pub baseline_shift: f32,
}

impl Default for FontRun {
    fn default() -> Self {
        FontRun {
            length: 0,
            face: NO_FACE,
            font_size: 14.0,
            style_index: 0,
            features: String::new(),
            language: String::new(),
            inline_box: None,
            baseline_shift: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PositionedGlyph {
    pub face: FaceId,
    pub font_size: f32,
    pub glyph: u32,
    /// The pen position on the baseline, from the layout's top-left.
    pub position: Point,
    pub style_index: u32,
    /// The byte offset the glyph came from.
    pub cluster: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextLine {
    /// First byte.
    pub start: usize,
    /// One past the last byte shown, before a mandatory break's characters.
    pub end: usize,
    /// Where the next line starts (after the break's characters / hanging spaces).
    pub next: usize,
    pub top: f32,
    pub height: f32,
    /// From the layout's top.
    pub baseline: f32,
    pub ascent: f32,
    pub descent: f32,
    /// Without hanging spaces.
    pub width: f32,
    /// Where the line starts in the paragraph's box (its alignment).
    pub x: f32,
    /// Into `glyphs()`.
    pub first_glyph: u32,
    pub glyph_count: u32,
}

/// A run as laid out (`TextLayout::runs()`): its text, the caller's style index, and how far its
/// own font — the run's face, not a fallback's — or its inline box reaches above and below the
/// baseline; its face and size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LaidOutRun {
    pub start: usize,
    pub end: usize,
    pub style_index: u32,
    pub ascent: f32,
    pub descent: f32,
    pub inline_box: bool,
    /// `FontRun::baseline_shift` (px, up).
    pub baseline_shift: f32,
    pub face: FaceId,
    /// Logical px.
    pub font_size: f32,
}

/// An inline box placed on its line (`TextLayout::inline_boxes()`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlacedInlineBox {
    /// The run's text.
    pub start: usize,
    pub end: usize,
    pub line: usize,
    /// From the layout's top-left: x from its caret position, y from the line's baseline.
    pub bounds: Rect,
    pub style_index: u32,
}

/// A piece of a range on one line (`TextLayout::glyph_rects()`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineRect {
    pub line: usize,
    pub rect: Rect,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaretAffinity {
    #[default]
    Downstream,
    Upstream,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParagraphStyle {
    /// None: one line per mandatory break.
    pub wrap_width: Option<f32>,
    /// Logical px; 0: the fonts' own.
    pub line_height: f32,
    /// Each line's place in the paragraph's box, `align_width` wide (none: the wrap width, else
    /// the widest line).
    pub align: TextAlign,
    pub align_width: Option<f32>,
    /// At most so many lines, the last one ending with an ellipsis where text was left out (0: no
    /// limit).
    pub max_lines: usize,
    /// Not wrapping: each line wider than this ends with an ellipsis where it is cut, as the last
    /// of `max_lines` does (CSS's `text-overflow: ellipsis`; none: lines as wide as their text).
    pub ellipsis_width: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct TextLayout {
    text: String,
    wrap_width: Option<f32>,
    box_width: f32,
    align: TextAlign,
    truncated: bool,
    size: Size,
    min_content_width: f32,
    max_content_width: f32,
    lines: Vec<TextLine>,
    glyphs: Vec<PositionedGlyph>,
    /// x of each offset 0..=len on the unwrapped shaped text (caret positions before wrapping).
    offset_x: Vec<f32>,
    /// Per line: the width a selection past the line's end gives its break (a space of its font).
    break_widths: Vec<f32>,
    runs: Vec<LaidOutRun>,
    inline_boxes: Vec<PlacedInlineBox>,
    /// The lines' visual runs of a paragraph with right-to-left text (none: all left to right).
    bidi: Option<Box<BidiLines>>,
}

/// A piece of a line of one direction, where it is drawn: logical bytes `start..end`, from `x`
/// (the layout's coordinates), `width` wide; right to left when `rtl`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VisualRun {
    pub start: usize,
    pub end: usize,
    pub rtl: bool,
    pub x: f32,
    pub width: f32,
}

/// Per line: its visual runs in visual order (empty: a line all left to right).
#[derive(Clone, Debug, Default)]
struct BidiLines {
    lines: Vec<Vec<VisualRun>>,
}

// ─── Runs and itemization ───────────────────────────────────────────────────────────────────────

/// A run against the text: clipped to it (at character boundaries), with a face that exists (or
/// `NO_FACE` in an empty collection) and a size that is a number ≥ 0.
#[derive(Clone)]
struct ResolvedRun<'r> {
    start: usize,
    end: usize,
    face: FaceId,
    font_size: f32,
    style_index: u32,
    /// Features and language; none for text past the runs.
    source: Option<&'r FontRun>,
    /// An inline box (sizes finite and ≥ 0).
    inline_box: Option<InlineBox>,
    /// `FontRun::baseline_shift` (finite).
    shift: f32,
}

fn usable_size(size: f32) -> f32 {
    if size.is_finite() && size > 0.0 {
        size
    } else {
        0.0
    }
}

fn usable_box(b: Option<InlineBox>) -> Option<InlineBox> {
    b.map(|b| InlineBox {
        width: usable_size(b.width),
        ascent: usable_size(b.ascent),
        descent: usable_size(b.descent),
    })
}

fn resolve_runs<'r>(
    fonts: &FontCollection,
    text: &str,
    runs: &'r [FontRun],
) -> Vec<ResolvedRun<'r>> {
    let length = text.len();
    let first = if fonts.face_count() > 0 { 0 } else { NO_FACE };
    let usable_face = |face: FaceId| {
        if (face as usize) < fonts.face_count() {
            face
        } else {
            first
        }
    };
    let mut out: Vec<ResolvedRun> = Vec::new();
    let mut pos = 0;
    for run in runs {
        if pos >= length {
            break;
        }
        if run.length == 0 {
            continue;
        }
        let end = if run.length >= length - pos {
            length
        } else {
            text.ceil_char_boundary(pos + run.length)
        };
        out.push(ResolvedRun {
            start: pos,
            end,
            face: usable_face(run.face),
            font_size: usable_size(run.font_size),
            style_index: run.style_index,
            source: Some(run),
            inline_box: usable_box(run.inline_box),
            shift: if run.baseline_shift.is_finite() {
                run.baseline_shift
            } else {
                0.0
            },
        });
        pos = end;
    }
    if pos < length || out.is_empty() {
        // Text past the runs (or an empty text, whose one line needs a font's height).
        let mut r = ResolvedRun {
            start: pos,
            end: length,
            face: first,
            font_size: 0.0,
            style_index: 0,
            source: None,
            inline_box: None,
            shift: 0.0,
        };
        if length == 0 && !runs.is_empty() {
            r.face = usable_face(runs[0].face);
            r.font_size = usable_size(runs[0].font_size);
            r.style_index = runs[0].style_index;
            r.source = Some(&runs[0]);
        } else if let Some(last) = runs.last() {
            r.font_size = usable_size(last.font_size);
            r.style_index = last.style_index;
        } else {
            r.font_size = FontRun::default().font_size;
        }
        out.push(r);
    }
    out
}

/// The features of a run's spec as HarfBuzz parses them; a token that is not one is left out.
fn parse_features(spec: &str) -> Vec<Feature> {
    spec.split([',', ' ', '\t'])
        .filter(|t| !t.is_empty() && t.is_ascii())
        .filter_map(|t| Feature::from_str(t).ok())
        .collect()
}

/// The run's language tag ("und" when it has none or one that is not ASCII).
fn language_of<'a>(run: &ResolvedRun<'a>) -> &'a str {
    match run.source {
        Some(s) if !s.language.is_empty() && s.language.is_ascii() => &s.language,
        _ => "und",
    }
}

fn is_real_script(s: Script) -> bool {
    s != Script::COMMON && s != Script::INHERITED && s != Script::UNKNOWN
}

/// Characters that take the face of what they follow instead of looking for one with a glyph:
/// controls, format characters (ZWJ, ZWSP, soft hyphen), separators, variation selectors.
fn follows_previous_face(c: char) -> bool {
    let u = c as u32;
    if u < 0x80 {
        return u < 0x20 || u == 0x7F;
    }
    if (0xFE00..=0xFE0F).contains(&u) || (0xE0100..=0xE01EF).contains(&u) {
        return true;
    }
    matches!(
        unicode::general_category(c),
        GeneralCategory::Control
            | GeneralCategory::Format
            | GeneralCategory::LineSeparator
            | GeneralCategory::ParagraphSeparator
            | GeneralCategory::Surrogate
    )
}

fn script_of(c: char) -> Script {
    if c.is_ascii() {
        return if c.is_ascii_alphabetic() {
            Script::LATIN
        } else {
            Script::COMMON
        };
    }
    unicode::script(c)
}

/// A run of one face and script within one font run: what HarfRust shapes at once (or an inline
/// box, which is not shaped).
struct Item {
    start: usize,
    end: usize,
    run: usize,
    face: FaceId,
    script: Script,
    inline_box: bool,
    /// Shaped right to left (an odd bidi level).
    rtl: bool,
}

/// An inline box is one cluster with no break inside: its own ends become grapheme boundaries,
/// the boundaries and break opportunities inside it go.
fn apply_inline_boxes(runs: &[ResolvedRun], graphemes: &mut Vec<usize>, breaks: &mut [BreakKind]) {
    for run in runs {
        if run.inline_box.is_none() || run.end <= run.start {
            continue;
        }
        let from = graphemes.partition_point(|&g| g < run.start);
        let to = from + graphemes[from..].partition_point(|&g| g <= run.end);
        graphemes.splice(from..to, [run.start, run.end]);
        for b in &mut breaks[run.start + 1..run.end] {
            *b = BreakKind::None;
        }
    }
}

/// Offsets [from, to) of one shaped cluster at x with `advance`: the graphemes in it share the
/// advance equally (carets inside a ligature), offsets inside a grapheme take its start's x.
#[allow(clippy::too_many_arguments)]
fn spread_cluster(
    offset_x: &mut [f32],
    filled: &mut usize,
    from: usize,
    to: usize,
    x: f32,
    advance: f32,
    graphemes: &[usize],
    g: &mut usize,
) {
    while *filled < from {
        offset_x[*filled] = x; // text the shaper left without glyphs
        *filled += 1;
    }
    if to <= from {
        return;
    }
    while *g < graphemes.len() && graphemes[*g] <= from {
        *g += 1;
    }
    let mut last = *g;
    while last < graphemes.len() && graphemes[last] < to {
        last += 1;
    }
    let count = 1 + (last - *g);
    let mut start = from;
    for k in 0..count {
        let end = if *g + k < last { graphemes[*g + k] } else { to };
        let gx = x + advance * k as f32 / count as f32;
        for o in &mut offset_x[start..end] {
            *o = gx;
        }
        start = end;
    }
    *g = last;
    *filled = to;
}

/// Controls and the tab are shaped as spaces (fonts have no glyphs for them) and then drawn as
/// nothing; a character keeps its byte offset as its cluster.
fn shaping_char(c: char) -> u32 {
    if c == '\t' || unicode::is_invisible_control(c) {
        ' ' as u32
    } else {
        c as u32
    }
}

/// Shapes the text: glyphs with their unwrapped pen x (position.x) and their offset from the
/// baseline (position.y, down), and the caret x of every offset.
#[allow(clippy::too_many_arguments)] // the paragraph's parts and the bidi levels, as one pass
fn shape(
    fonts: &FontCollection,
    text: &str,
    runs: &[ResolvedRun],
    graphemes: &[usize],
    glyphs: &mut Vec<PositionedGlyph>,
    offset_x: &mut Vec<f32>,
    levels: Option<&[u8]>,
    advances: &mut Vec<f32>,
) {
    let s = text.as_bytes();
    let n = s.len();
    glyphs.clear();
    glyphs.reserve(n);
    offset_x.clear();
    offset_x.resize(n + 1, 0.0);

    // Itemization: whole grapheme clusters at a time, the face of the cluster's first character
    // (the run's face where it has a glyph, else the fallback's), the script of the run of text
    // (common characters such as spaces and punctuation join their neighbours).
    let mut items: Vec<Item> = Vec::new();
    let mut g = 0;
    for (r, run) in runs.iter().enumerate() {
        if run.inline_box.is_some() {
            if run.end > run.start {
                items.push(Item {
                    start: run.start,
                    end: run.end,
                    run: r,
                    face: run.face,
                    script: Script::COMMON,
                    inline_box: true,
                    rtl: false,
                });
            }
            continue;
        }
        let mut pos = run.start;
        while pos < run.end {
            while g < graphemes.len() && graphemes[g] <= pos {
                g += 1;
            }
            let end = if g < graphemes.len() {
                graphemes[g].min(run.end)
            } else {
                run.end
            };
            let c = char_at(s, pos).0;
            let same_run = items.last().is_some_and(|i| i.run == r);
            let face = if follows_previous_face(c) {
                if same_run {
                    items.last().map_or(run.face, |i| i.face)
                } else {
                    run.face
                }
            } else {
                match fonts.face_for(c, run.face) {
                    NO_FACE => run.face, // nobody has it: the run's .notdef
                    f => f,
                }
            };
            let script = script_of(c);
            let real = is_real_script(script);
            let rtl = levels.is_some_and(|l| l[pos] % 2 == 1);
            match items.last_mut() {
                Some(last)
                    if same_run
                        && last.face == face
                        && last.rtl == rtl
                        && (!real || last.script == Script::COMMON || last.script == script) =>
                {
                    last.end = end;
                    if real {
                        last.script = script;
                    }
                }
                _ => items.push(Item {
                    start: pos,
                    end,
                    run: r,
                    face,
                    script: if real { script } else { Script::COMMON },
                    inline_box: false,
                    rtl,
                }),
            }
            pos = end;
        }
    }

    SHAPING_BUFFER.with_borrow_mut(|buffer| {
        shape_items(
            fonts,
            text,
            runs,
            graphemes,
            &items,
            buffer,
            glyphs,
            offset_x,
            advances,
            levels.is_some(),
        )
    });
}

thread_local! {
    /// One buffer for every shaping call of the thread.
    static SHAPING_BUFFER: std::cell::RefCell<Buffer> = std::cell::RefCell::new(Buffer::new());
}

/// The characters around an item, as shaping context: up to five, in the order HarfRust takes
/// them (the ones before nearest first).
fn context(chars: impl Iterator<Item = char>) -> ([u32; 5], usize) {
    let mut out = [0u32; 5];
    let mut len = 0;
    for c in chars.take(5) {
        out[len] = shaping_char(c);
        len += 1;
    }
    (out, len)
}

/// A plan of the paragraph: its face, script and run.
type PlanSlot = (FaceId, Option<Script>, usize, Option<Arc<ShapePlan>>);

#[allow(clippy::too_many_arguments)]
fn shape_items(
    fonts: &FontCollection,
    text: &str,
    runs: &[ResolvedRun],
    graphemes: &[usize],
    items: &[Item],
    buffer: &mut Buffer,
    glyphs: &mut Vec<PositionedGlyph>,
    offset_x: &mut [f32],
    advances: &mut Vec<f32>,
    bidi: bool,
) {
    advances.clear();
    let s = text.as_bytes();
    let n = s.len();
    let mut shapers: Vec<(FaceId, ShaperFont)> = Vec::new();
    // The plans of this paragraph by face, script and run (whose language and features are one).
    let mut plans: Vec<PlanSlot> = Vec::new();
    let mut pen = 0.0f32;
    let mut filled = 0;
    let mut spread_index = 0;
    let mut features: Vec<Feature> = Vec::new();
    let mut features_run = usize::MAX;
    for item in items {
        let run = &runs[item.run];
        if item.inline_box {
            // One cluster as wide as the box, every offset inside it at its start.
            while filled < item.end {
                offset_x[filled] = pen;
                filled += 1;
            }
            pen += run.inline_box.map_or(0.0, |b| b.width);
            continue;
        }
        let Some(font) = fonts.font(item.face) else {
            spread_cluster(
                offset_x,
                &mut filled,
                item.start,
                item.end,
                pen,
                0.0,
                graphemes,
                &mut spread_index,
            );
            continue;
        };
        if features_run != item.run {
            features = run
                .source
                .map(|s| parse_features(&s.features))
                .unwrap_or_default();
            features_run = item.run;
        }
        buffer.clear();
        buffer.set_cluster_level(ClusterLevel::MonotoneGraphemes);
        // The paragraph around the item as context, so shaping sees the item's neighbours.
        let (pre, len) = context(text[..item.start].chars().rev());
        buffer.set_pre_context_codepoints(&pre[..len]);
        let (post, len) = context(text[item.end..].chars());
        buffer.set_post_context_codepoints(&post[..len]);
        for (i, c) in text[item.start..item.end].char_indices() {
            buffer.push(shaping_char(c), (item.start + i) as u32);
        }
        buffer.set_direction(if item.rtl {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        });
        if item.script != Script::COMMON {
            buffer.set_script(Some(item.script));
        }
        let language = language_of(run);
        buffer.set_language(Language::new(language));
        buffer.guess_segment_properties();
        let mut flags = BufferFlags::empty();
        if item.start == 0 {
            flags |= BufferFlags::BEGINNING_OF_TEXT;
        }
        if item.end == n {
            flags |= BufferFlags::END_OF_TEXT;
        }
        buffer.set_flags(flags);
        let script = buffer.script();
        let plan = match plans
            .iter()
            .find(|p| p.0 == item.face && p.1 == script && p.2 == item.run)
        {
            Some(p) => p.3.clone(),
            None => {
                let key = PlanKey {
                    face: item.face,
                    script,
                    language: language.to_string(),
                    features: run.source.map(|s| s.features.clone()).unwrap_or_default(),
                };
                let plan = fonts.plan(key, &features);
                plans.push((item.face, script, item.run, plan.clone()));
                plan
            }
        };
        let shaper = match shapers.iter().position(|(f, _)| *f == item.face) {
            Some(i) => &shapers[i].1,
            None => {
                shapers.push((item.face, ShaperFont::new(font)));
                &shapers[shapers.len() - 1].1
            }
        };
        // (The cached plans are left to right: a right-to-left item is shaped with its own.)
        let options = ShapeOptions::new()
            .plan(if item.rtl { None } else { plan.as_deref() })
            .features(&features);
        if harfrust::shape(shaper, buffer, options).is_err() {
            buffer.clear();
        }

        // Right to left, the shaper gives the glyphs in visual order: taken back to the text's
        // order here (clusters ascending), the line mirrors them where it is drawn (apply_bidi).
        let reversed: (Vec<harfrust::GlyphInfo>, Vec<harfrust::GlyphPosition>);
        let (info, positions): (&[harfrust::GlyphInfo], &[harfrust::GlyphPosition]) = if item.rtl {
            reversed = (
                buffer.glyph_infos().iter().rev().copied().collect(),
                buffer.glyph_positions().iter().rev().copied().collect(),
            );
            (&reversed.0, &reversed.1)
        } else {
            (buffer.glyph_infos(), buffer.glyph_positions())
        };
        let count = info.len().min(positions.len());
        let upem = fonts.units_per_em(item.face);
        let scale = if upem > 0 {
            run.font_size / upem as f32
        } else {
            0.0
        };
        let mut i = 0;
        while i < count {
            let cluster = (info[i].cluster as usize).clamp(item.start, item.end);
            let first = char_at(s, cluster.min(n - 1)).0;
            let invisible = unicode::is_invisible_control(first);
            let mut advance = 0.0f32;
            let mut j = i;
            while j < count && info[j].cluster == info[i].cluster {
                if !invisible {
                    // A line break or control: no glyph, no width.
                    let mut glyph_advance = positions[j].x_advance as f32 * scale;
                    if first == '\t' {
                        glyph_advance *= TAB_SPACES;
                    }
                    glyphs.push(PositionedGlyph {
                        face: item.face,
                        font_size: run.font_size,
                        glyph: info[j].glyph_id,
                        position: Point {
                            x: pen + advance + positions[j].x_offset as f32 * scale,
                            y: -(positions[j].y_offset as f32) * scale - run.shift,
                        },
                        style_index: run.style_index,
                        cluster,
                    });
                    if bidi {
                        advances.push(glyph_advance);
                    }
                    advance += glyph_advance;
                }
                j += 1;
            }
            let cluster_end = if j < count {
                (info[j].cluster as usize).clamp(cluster, item.end)
            } else {
                item.end
            };
            spread_cluster(
                offset_x,
                &mut filled,
                cluster,
                cluster_end,
                pen,
                advance,
                graphemes,
                &mut spread_index,
            );
            pen += advance;
            i = j;
        }
        spread_cluster(
            offset_x,
            &mut filled,
            item.end,
            item.end,
            pen,
            0.0,
            graphemes,
            &mut spread_index,
        );
    }
    while filled <= n {
        offset_x[filled] = pen;
        filled += 1;
    }
}

// ─── Truncation ─────────────────────────────────────────────────────────────────────────────────

/// The ellipsis in the font of the text before it (a fallback's when that has none; three full
/// stops when nobody has one): the mark's glyph, how many and each one's advance.
struct Ellipsis {
    mark: PositionedGlyph,
    count: usize,
    advance: f32,
}

fn ellipsis_of(fonts: &FontCollection, run: &ResolvedRun) -> Ellipsis {
    let mut e = Ellipsis {
        mark: PositionedGlyph {
            font_size: run.font_size,
            style_index: run.style_index,
            ..Default::default()
        },
        count: 1,
        advance: 0.0,
    };
    let glyph_of = |e: &mut Ellipsis, face: FaceId, c: char| -> bool {
        let Some(glyph) = fonts.nominal_glyph(face, c) else {
            return false;
        };
        e.mark.face = face;
        e.mark.glyph = glyph;
        e.advance =
            fonts.h_advance(face, glyph) * run.font_size / fonts.units_per_em(face).max(1) as f32;
        true
    };
    if glyph_of(&mut e, run.face, '\u{2026}') {
        return e;
    }
    let fallback = fonts.face_for('\u{2026}', run.face);
    if fallback == NO_FACE || !glyph_of(&mut e, fallback, '\u{2026}') {
        e.count = 3;
        glyph_of(&mut e, run.face, '.');
    }
    e
}

/// The end without the spaces that hang there.
fn visible_end(text: &str, start: usize, mut end: usize) -> usize {
    let s = text.as_bytes();
    while end > start {
        let (c, at) = char_before(s, end);
        if !unicode::is_hanging_space(c) {
            break;
        }
        end = at;
    }
    end
}

/// The run an offset is in (the last one past them).
fn run_at(runs: &[ResolvedRun], offset: usize) -> usize {
    let i = runs.partition_point(|r| r.end <= offset);
    if i == runs.len() { runs.len() - 1 } else { i }
}

/// A line cut where it no longer fits `room` with the ellipsis after it; the glyphs from the cut
/// up to `erase_to` go, the mark takes their place.
#[allow(clippy::too_many_arguments)]
fn cut_line(
    text: &str,
    x: &[f32],
    fonts: &FontCollection,
    runs: &[ResolvedRun],
    graphemes: &[usize],
    glyphs: &mut Vec<PositionedGlyph>,
    line: &mut TextLine,
    room: f32,
    erase_to: usize,
) {
    let at = line.start.max(line.end.saturating_sub(1));
    let e = ellipsis_of(fonts, &runs[run_at(runs, at)]);
    let marks = e.advance * e.count as f32;
    // Shortened by whole graphemes until the ellipsis fits; no spaces before it.
    let mut cut = visible_end(text, line.start, line.end);
    while cut > line.start && x[cut] - x[line.start] + marks > room {
        let it = graphemes.partition_point(|&g| g < cut);
        cut = if it == 0 {
            line.start
        } else {
            line.start.max(graphemes[it - 1])
        };
        cut = visible_end(text, line.start, cut);
    }
    line.end = cut;
    line.width = x[cut] - x[line.start] + marks;
    let from = glyphs
        .iter()
        .position(|g| g.cluster >= cut)
        .unwrap_or(glyphs.len());
    let to = from
        + glyphs[from..]
            .iter()
            .position(|g| g.cluster >= erase_to)
            .unwrap_or(glyphs.len() - from);
    let marks: Vec<PositionedGlyph> = (0..e.count)
        .map(|k| PositionedGlyph {
            cluster: cut,
            position: Point {
                x: x[cut] + e.advance * k as f32,
                y: 0.0,
            },
            ..e.mark
        })
        .collect();
    glyphs.splice(from..to, marks);
}

fn truncate(
    layout: &mut TextLayout,
    fonts: &FontCollection,
    runs: &[ResolvedRun],
    graphemes: &[usize],
    glyphs: &mut Vec<PositionedGlyph>,
    wrap_width: Option<f32>,
    style: &ParagraphStyle,
) {
    let n = layout.text.len();
    layout.truncated = false;
    // At most max_lines lines: the last one shown ends with an ellipsis where text was left out.
    if style.max_lines > 0 && layout.lines.len() > style.max_lines {
        layout.lines.truncate(style.max_lines);
        layout.truncated = true;
        let room = wrap_width.map_or(f32::INFINITY, |w| w + WIDTH_EPSILON);
        let last = layout.lines.last_mut().expect("max_lines > 0");
        cut_line(
            &layout.text,
            &layout.offset_x,
            fonts,
            runs,
            graphemes,
            glyphs,
            last,
            room,
            n,
        );
        last.next = n;
    }
    // Not wrapping, a line wider than ellipsis_width ends with an ellipsis where it is cut (CSS's
    // text-overflow: ellipsis).
    let Some(width) = style.ellipsis_width else {
        return;
    };
    let room = width + WIDTH_EPSILON;
    for line in &mut layout.lines {
        if line.width > room {
            layout.truncated = true;
            let erase_to = line.next;
            cut_line(
                &layout.text,
                &layout.offset_x,
                fonts,
                runs,
                graphemes,
                glyphs,
                line,
                room,
                erase_to,
            );
        }
    }
}

// ─── Wrapping ───────────────────────────────────────────────────────────────────────────────────

/// Breaks the shaped text into lines and places the glyphs on them.
fn wrap(
    layout: &mut TextLayout,
    fonts: &FontCollection,
    runs: &[ResolvedRun],
    mut glyphs: Vec<PositionedGlyph>,
    graphemes: &[usize],
    breaks: &[BreakKind],
    style: &ParagraphStyle,
) {
    let n = layout.text.len();
    let mut wrap_width = style.wrap_width.filter(|w| !w.is_nan());
    if let Some(w) = wrap_width
        && w < 0.0
    {
        wrap_width = Some(0.0);
    }
    layout.wrap_width = wrap_width;
    let text = layout.text.as_str();
    let s = text.as_bytes();
    let x = &layout.offset_x;

    // Where a mandatory break's characters start (LF, CR LF, U+2028…), or `b` without them.
    let break_start = |b: usize| -> usize {
        if b == 0 {
            return b;
        }
        let (c, at) = char_before(s, b);
        if !unicode::is_mandatory_break(c) {
            return b;
        }
        if c == '\n' && at >= 1 && s[at - 1] == b'\r' {
            return at - 1;
        }
        at
    };
    let width_of = |start: usize, end: usize| x[end] - x[start];

    // Min- and max-content widths.
    let (mut min_content, mut max_content) = (0.0f32, 0.0f32);
    let (mut segment, mut line_start) = (0, 0);
    for (b, &kind) in breaks.iter().enumerate().skip(1) {
        if kind == BreakKind::None {
            continue;
        }
        let shown = if kind == BreakKind::Mandatory {
            break_start(b)
        } else {
            b
        };
        min_content = min_content.max(width_of(
            segment,
            visible_end(text, segment, segment.max(shown)),
        ));
        segment = b;
        if kind == BreakKind::Mandatory {
            max_content = max_content.max(width_of(
                line_start,
                visible_end(text, line_start, line_start.max(shown)),
            ));
            line_start = b;
        }
    }
    layout.min_content_width = min_content;
    layout.max_content_width = max_content;

    // Greedy wrapping: the last allowed break that fits; a word wider than the line breaks at the
    // last grapheme that fits (at least one per line).
    let mut lines: Vec<TextLine> = Vec::new();
    let limit = wrap_width.map_or(0.0, |w| w + WIDTH_EPSILON);
    let mut start = 0;
    if n > 0 {
        loop {
            let mut line_end = n;
            let mut mandatory = true;
            let mut last_fit: Option<usize> = None;
            for (b, &kind) in breaks.iter().enumerate().take(n + 1).skip(start + 1) {
                if kind == BreakKind::None {
                    continue;
                }
                let shown = if kind == BreakKind::Mandatory {
                    break_start(b)
                } else {
                    b
                };
                let visible = visible_end(text, start, start.max(shown));
                if wrap_width.is_some() && width_of(start, visible) > limit {
                    if let Some(fit) = last_fit {
                        line_end = fit;
                        mandatory = false;
                        break;
                    }
                    let mut it = graphemes.partition_point(|&g| g <= start);
                    let mut fit = graphemes.get(it).copied().unwrap_or(n);
                    while it < graphemes.len() && graphemes[it] < visible {
                        if width_of(start, graphemes[it]) > limit {
                            break;
                        }
                        fit = graphemes[it];
                        it += 1;
                    }
                    if fit < visible {
                        line_end = fit;
                        mandatory = false;
                        break;
                    }
                    // One grapheme wider than the line: it stays whole, with its spaces.
                }
                if kind == BreakKind::Mandatory {
                    line_end = b;
                    mandatory = true;
                    break;
                }
                last_fit = Some(b);
            }
            let end = if mandatory {
                start.max(break_start(line_end))
            } else {
                line_end
            };
            lines.push(TextLine {
                start,
                end,
                next: line_end,
                width: width_of(start, visible_end(text, start, end)),
                ..Default::default()
            });
            if line_end >= n {
                if end < n {
                    // The text ends with a line break: an empty line after it.
                    lines.push(TextLine {
                        start: n,
                        end: n,
                        next: n,
                        ..Default::default()
                    });
                }
                break;
            }
            start = line_end;
        }
    }
    if n == 0 {
        lines.push(TextLine::default());
    }
    layout.lines = lines;

    truncate(
        layout,
        fonts,
        runs,
        graphemes,
        &mut glyphs,
        wrap_width,
        style,
    );

    // Line metrics from the runs' own fonts (not their fallbacks', so an emoji never makes a line
    // taller), CSS's half-leading, and the glyphs placed on their lines.
    #[derive(Clone, Copy, Default)]
    struct RunMetrics {
        ascent: f32,
        descent: f32,
        gap: f32,
        space: f32,
    }
    let mut metrics = vec![RunMetrics::default(); runs.len()];
    layout.runs.clear();
    layout.runs.reserve(runs.len());
    for (r, run) in runs.iter().enumerate() {
        let m = fonts.metrics(run.face);
        let size = run.font_size;
        metrics[r] = RunMetrics {
            ascent: m.ascent * size,
            descent: m.descent * size,
            gap: m.line_gap * size,
            space: 0.0,
        };
        if let Some(b) = run.inline_box {
            // The box in place of its text's font.
            metrics[r] = RunMetrics {
                ascent: b.ascent,
                descent: b.descent,
                ..Default::default()
            };
        } else if run.shift != 0.0 {
            // A raised or lowered run reaches that much higher and less low (or the other way).
            metrics[r].ascent = (metrics[r].ascent + run.shift).max(0.0);
            metrics[r].descent = (metrics[r].descent - run.shift).max(0.0);
        }
        layout.runs.push(LaidOutRun {
            start: run.start,
            end: run.end,
            style_index: run.style_index,
            ascent: metrics[r].ascent,
            descent: metrics[r].descent,
            inline_box: run.inline_box.is_some(),
            baseline_shift: if run.inline_box.is_some() {
                0.0
            } else {
                run.shift
            },
            face: run.face,
            font_size: size,
        });
        if let Some(space) = fonts.nominal_glyph(run.face, ' ') {
            metrics[r].space = fonts.h_advance(run.face, space) * size
                / fonts.units_per_em(run.face).max(1) as f32;
        }
    }
    let x = &layout.offset_x;
    layout.break_widths.clear();
    layout.break_widths.resize(layout.lines.len(), 0.0);
    let line_count = layout.lines.len();
    let mut gi = 0;
    let mut top = 0.0f32;
    let mut width = 0.0f32;
    for li in 0..line_count {
        let line = &mut layout.lines[li];
        let (mut ascent, mut descent, mut tallest) = (0.0f32, 0.0f32, 0.0f32);
        if line.end > line.start {
            let mut r = run_at(runs, line.start);
            while r < runs.len() && runs[r].start < line.end {
                let m = &metrics[r];
                ascent = ascent.max(m.ascent);
                descent = descent.max(m.descent);
                tallest = tallest.max(m.ascent + m.descent + m.gap);
                r += 1;
            }
        } else {
            let m = &metrics[run_at(runs, line.start)];
            ascent = m.ascent;
            descent = m.descent;
            tallest = m.ascent + m.descent + m.gap;
        }
        let height = if style.line_height > 0.0 {
            style.line_height
        } else {
            tallest.max(ascent + descent)
        };
        line.top = top;
        line.height = height;
        line.ascent = ascent;
        line.descent = descent;
        line.baseline = top + (height - (ascent + descent)) / 2.0 + ascent;
        layout.break_widths[li] = metrics[run_at(runs, line.end)].space;
        top += height;
        width = width.max(line.width);

        let last = li + 1 == line_count;
        let origin_x = x[line.start];
        line.first_glyph = gi as u32;
        while gi < glyphs.len() && (last || glyphs[gi].cluster < line.next) {
            glyphs[gi].position.x -= origin_x;
            glyphs[gi].position.y += line.baseline;
            gi += 1;
        }
        line.glyph_count = gi as u32 - line.first_glyph;
    }
    layout.size = Size { width, height: top };

    // Each line in the paragraph's box (Alignment): its x, its glyphs with it.
    let mut box_width = width;
    if let Some(w) = style.align_width.filter(|w| w.is_finite()) {
        box_width = w.max(0.0);
    } else if let Some(w) = wrap_width {
        box_width = w;
    }
    layout.box_width = box_width;
    layout.align = style.align;
    for line in &mut layout.lines {
        line.x = match style.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => ((box_width - line.width) / 2.0).max(0.0),
            TextAlign::Right => (box_width - line.width).max(0.0),
        };
        if line.x == 0.0 {
            continue;
        }
        let first = line.first_glyph as usize;
        for g in &mut glyphs[first..first + line.glyph_count as usize] {
            g.position.x += line.x;
        }
    }
    layout.glyphs = glyphs;

    // The inline boxes on their lines.
    layout.inline_boxes.clear();
    for run in runs {
        let Some(b) = run.inline_box else {
            continue;
        };
        if run.end <= run.start {
            continue;
        }
        let li = layout.line_index(run.start, CaretAffinity::Downstream);
        let line = &layout.lines[li];
        let bx = line.x + layout.offset_x[run.start] - layout.offset_x[line.start];
        layout.inline_boxes.push(PlacedInlineBox {
            start: run.start,
            end: run.end,
            line: li,
            bounds: Rect::from_ltrb(
                bx,
                line.baseline - b.ascent,
                bx + b.width,
                line.baseline + b.descent,
            ),
            style_index: run.style_index,
        });
    }
}

// ─── Building ───────────────────────────────────────────────────────────────────────────────────

/// The longest text laid out (clusters are 32-bit).
const MAX_TEXT: usize = (u32::MAX / 2) as usize;

fn segment(text: &str, runs: &[ResolvedRun]) -> (Vec<usize>, Vec<BreakKind>) {
    let mut graphemes = Vec::new();
    grapheme_boundaries(text, &mut graphemes);
    let mut breaks = Vec::new();
    line_breaks_with(text, &graphemes, &mut breaks);
    apply_inline_boxes(runs, &mut graphemes, &mut breaks);
    (graphemes, breaks)
}

/// Shapes `text` with `runs` and wraps it. Runs with `NO_FACE`, or text past their total length,
/// use the first face of the collection. Never fails: missing glyphs are shaped as .notdef.
pub fn layout_paragraph(
    fonts: &FontCollection,
    text: &str,
    runs: &[FontRun],
    style: &ParagraphStyle,
) -> TextLayout {
    let text = if text.len() > MAX_TEXT {
        &text[..text.floor_char_boundary(MAX_TEXT)]
    } else {
        text
    };
    let mut layout = TextLayout {
        text: text.to_string(),
        ..Default::default()
    };
    let resolved = resolve_runs(fonts, text, runs);
    let (graphemes, breaks) = segment(text, &resolved);
    let mut glyphs = Vec::new();
    let mut offset_x = Vec::new();
    let levels = bidi_levels(text);
    let mut advances = Vec::new();
    shape(
        fonts,
        text,
        &resolved,
        &graphemes,
        &mut glyphs,
        &mut offset_x,
        levels.as_deref(),
        &mut advances,
    );
    layout.offset_x = offset_x;
    wrap(
        &mut layout,
        fonts,
        &resolved,
        glyphs,
        &graphemes,
        &breaks,
        style,
    );
    if levels.is_some() {
        apply_bidi(&mut layout, &advances);
    }
    layout
}

// ─── Bidirectional text ─────────────────────────────────────────────────────────────────────────
//
// UAX #9 through unicode-bidi: a paragraph with a right-to-left character (Hebrew, Arabic, an RLE,
// RLO or RLI) gets its embedding levels; its items are shaped in their direction (a right-to-left
// item's glyphs kept in the text's order, clusters ascending), lines are broken in the text's
// order as any paragraph's, and each line's runs are then put in visual order (L1, L2) and its
// glyphs moved there — a right-to-left run mirrored in its place. Carets, hit tests and
// selections ask the line's visual runs. A paragraph all left to right never comes here.

/// The paragraph's embedding levels by byte; none when it has no right-to-left character.
fn bidi_levels(text: &str) -> Option<Vec<u8>> {
    use unicode_bidi::BidiClass as C;
    let rtl = text.chars().any(|c| {
        matches!(
            unicode_bidi::bidi_class(c),
            C::R | C::AL | C::RLE | C::RLO | C::RLI
        )
    });
    if !rtl {
        return None;
    }
    let info = unicode_bidi::BidiInfo::new(text, None);
    Some(info.levels.iter().map(|l| l.number()).collect())
}

/// Each line's runs in visual order, its glyphs where they go.
fn apply_bidi(layout: &mut TextLayout, advances: &[f32]) {
    let info = unicode_bidi::BidiInfo::new(&layout.text, None);
    let x = &layout.offset_x;
    let mut lines = Vec::with_capacity(layout.lines.len());
    for line in &layout.lines {
        let Some(para) = info
            .paragraphs
            .iter()
            .find(|p| p.range.contains(&line.start))
        else {
            lines.push(Vec::new());
            continue;
        };
        let end = line.end.min(para.range.end);
        if end <= line.start {
            lines.push(Vec::new());
            continue;
        }
        let (levels, runs) = info.visual_runs(para, line.start..end);
        if runs.len() == 1 && levels[runs[0].start].is_ltr() {
            lines.push(Vec::new());
            continue;
        }
        let mut pen = line.x;
        let visual: Vec<VisualRun> = runs
            .iter()
            .map(|r| {
                let width = x[r.end] - x[r.start];
                let v = VisualRun {
                    start: r.start,
                    end: r.end,
                    rtl: levels[r.start].is_rtl(),
                    x: pen,
                    width,
                };
                pen += width;
                v
            })
            .collect();
        // The glyphs: each into its run's place (by the cluster it came from).
        let origin = x[line.start] - line.x;
        let first = line.first_glyph as usize;
        let last = (first + line.glyph_count as usize).min(layout.glyphs.len());
        for (gi, g) in layout.glyphs[..last].iter_mut().enumerate().skip(first) {
            let Some(r) = visual
                .iter()
                .find(|r| r.start <= g.cluster && g.cluster < r.end)
            else {
                continue; // (hanging spaces: where they were)
            };
            let logical = g.position.x + origin; // the unwrapped x
            let into = logical - x[r.start];
            g.position.x = if r.rtl {
                let advance = advances.get(gi).copied().unwrap_or(0.0);
                r.x + r.width - into - advance
            } else {
                r.x + into
            };
        }
        lines.push(visual);
    }
    layout.bidi = Some(Box::new(BidiLines { lines }));
}

/// Wraps an existing layout at another width without shaping again.
pub fn rewrap_paragraph(
    fonts: &FontCollection,
    layout: &TextLayout,
    runs: &[FontRun],
    style: &ParagraphStyle,
) -> TextLayout {
    let text = layout.text.as_str();
    // (A truncated layout lacks the glyphs it left out: shaped again.)
    if layout.offset_x.len() != text.len() + 1
        || layout.lines.is_empty()
        || layout.truncated
        || layout.bidi.is_some()
    {
        return layout_paragraph(fonts, text, runs, style);
    }
    let mut out = TextLayout {
        text: layout.text.clone(),
        offset_x: layout.offset_x.clone(),
        ..Default::default()
    };
    // Back to the unwrapped positions the shaper gave.
    let mut glyphs = layout.glyphs.clone();
    for line in &layout.lines {
        let origin_x = layout.offset_x[line.start] - line.x;
        let first = line.first_glyph as usize;
        let end = (first + line.glyph_count as usize).min(glyphs.len());
        for g in &mut glyphs[first.min(end)..end] {
            g.position.x += origin_x;
            g.position.y -= line.baseline;
        }
    }
    let resolved = resolve_runs(fonts, text, runs);
    let (graphemes, breaks) = segment(text, &resolved);
    wrap(
        &mut out, fonts, &resolved, glyphs, &graphemes, &breaks, style,
    );
    out
}

// ─── Questions ──────────────────────────────────────────────────────────────────────────────────

impl TextLayout {
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn len(&self) -> usize {
        self.text.len()
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub fn wrap_width(&self) -> Option<f32> {
        self.wrap_width
    }
    /// The box the lines are aligned in (`align_width`, else the wrap width, else the widest
    /// line).
    pub fn box_width(&self) -> f32 {
        self.box_width
    }
    pub fn align(&self) -> TextAlign {
        self.align
    }
    /// Lines were left out (`max_lines`) or cut (`ellipsis_width`): such a line ends with an
    /// ellipsis glyph.
    pub fn truncated(&self) -> bool {
        self.truncated
    }
    /// The widest line (without hanging spaces) and the lines' height.
    pub fn size(&self) -> Size {
        self.size
    }
    pub fn lines(&self) -> &[TextLine] {
        &self.lines
    }
    pub fn glyphs(&self) -> &[PositionedGlyph] {
        &self.glyphs
    }
    /// The widest unbreakable piece (CSS min-content).
    pub fn min_content_width(&self) -> f32 {
        self.min_content_width
    }
    /// The width unwrapped (max-content).
    pub fn max_content_width(&self) -> f32 {
        self.max_content_width
    }
    /// The runs as laid out, in order (the caller's, clipped to the text, and one for text past
    /// them).
    pub fn runs(&self) -> &[LaidOutRun] {
        &self.runs
    }
    /// Every inline box, in text order.
    pub fn inline_boxes(&self) -> &[PlacedInlineBox] {
        &self.inline_boxes
    }

    fn x(&self, offset: usize) -> f32 {
        self.offset_x.get(offset).copied().unwrap_or(0.0)
    }

    /// A line's runs in visual order when the paragraph has right-to-left text and the line is not
    /// all left to right; empty otherwise.
    pub fn visual_runs(&self, line: usize) -> &[VisualRun] {
        self.bidi
            .as_ref()
            .and_then(|b| b.lines.get(line))
            .map_or(&[], Vec::as_slice)
    }

    /// Whether the paragraph has right-to-left text (its lines' visual runs).
    pub fn is_bidi(&self) -> bool {
        self.bidi.is_some()
    }

    /// x of offset `o` in visual run `r`.
    fn run_x(&self, r: &VisualRun, o: usize) -> f32 {
        let into = self.x(o.clamp(r.start, r.end)) - self.x(r.start);
        if r.rtl {
            r.x + r.width - into
        } else {
            r.x + into
        }
    }

    /// The visual run of a line a caret at `o` is drawn in: the one `o` is inside, at a boundary
    /// the one starting there (Downstream) or ending there (Upstream).
    fn run_of(runs: &[VisualRun], o: usize, affinity: CaretAffinity) -> Option<&VisualRun> {
        let inside = runs.iter().find(|r| r.start < o && o < r.end);
        let starts = runs.iter().find(|r| r.start == o);
        let ends = runs.iter().find(|r| r.end == o);
        inside.or(match affinity {
            CaretAffinity::Downstream => starts.or(ends),
            CaretAffinity::Upstream => ends.or(starts),
        })
    }

    /// The line an offset is on; at a wrap point Downstream gives the next line, Upstream this
    /// one.
    pub fn line_index(&self, offset: usize, affinity: CaretAffinity) -> usize {
        if self.lines.is_empty() {
            return 0;
        }
        let offset = offset.min(self.len());
        let index = self.lines.partition_point(|l| l.start <= offset).max(1) - 1;
        if affinity == CaretAffinity::Upstream && index > 0 {
            let previous = &self.lines[index - 1];
            if previous.next == offset && previous.end == previous.next {
                return index - 1; // the end of a wrapped line
            }
        }
        index
    }

    /// x of the caret before `offset` on its line (offsets inside a grapheme cluster or ligature
    /// are spread over its advance by graphemes).
    pub fn caret_x(&self, offset: usize, affinity: CaretAffinity) -> f32 {
        if self.lines.is_empty() {
            return 0.0;
        }
        let li = self.line_index(offset, affinity);
        let line = &self.lines[li];
        let o = offset.clamp(line.start, line.end);
        let runs = self.visual_runs(li);
        if let Some(r) = Self::run_of(runs, o, affinity) {
            return self.run_x(r, o);
        }
        line.x + self.x(o) - self.x(line.start)
    }

    /// The caret: a 0-wide rectangle as tall as its line.
    pub fn caret_rect(&self, offset: usize, affinity: CaretAffinity) -> Rect {
        if self.lines.is_empty() {
            return Rect::default();
        }
        let line = &self.lines[self.line_index(offset, affinity)];
        let x = self.caret_x(offset, affinity);
        Rect::from_ltrb(x, line.top, x, line.top + line.height)
    }

    /// The caret stop of a line nearest to `at` (the layout's x); the line's end only when
    /// `soft_end` allows it or the line does not end at a wrap.
    fn nearest(&self, li: usize, at: f32, soft_end: bool) -> usize {
        let line = &self.lines[li];
        let px = at - line.x; // from the line's start
        let wraps = line.end == line.next && li + 1 < self.lines.len() && line.end > line.start;
        let end = if wraps && !soft_end {
            self.previous_caret_stop(line.end)
        } else {
            line.end
        };
        if !self.visual_runs(li).is_empty() {
            // Right to left in it: the stop whose caret is nearest, wherever it is drawn.
            let mut best = line.start;
            let mut best_distance = f32::INFINITY;
            let mut o = line.start;
            loop {
                for affinity in [CaretAffinity::Downstream, CaretAffinity::Upstream] {
                    if let Some(r) = Self::run_of(self.visual_runs(li), o, affinity) {
                        let d = (self.run_x(r, o) - at).abs();
                        if d < best_distance {
                            best = o;
                            best_distance = d;
                        }
                    }
                }
                if o >= end {
                    break;
                }
                o = self.next_caret_stop(o).min(end);
            }
            return best;
        }
        let origin = self.x(line.start);
        let mut best = line.start;
        let mut best_distance = px.abs();
        let mut o = line.start;
        while o < end {
            o = self.next_caret_stop(o).min(end);
            let ox = self.x(o) - origin;
            let distance = (ox - px).abs();
            if distance < best_distance {
                best = o;
                best_distance = distance;
            } else if ox > px {
                break;
            }
        }
        best
    }

    /// The nearest caret stop to a point (lines above the first count as the first, below the
    /// last as the last), and the affinity a caret placed there should have.
    pub fn offset_at(&self, p: Point) -> (usize, CaretAffinity) {
        if self.lines.is_empty() {
            return (0, CaretAffinity::Downstream);
        }
        let li = self
            .lines
            .partition_point(|l| !(p.y < l.top + l.height))
            .min(self.lines.len() - 1);
        let offset = self.nearest(li, p.x, true);
        let line = &self.lines[li];
        let upstream = offset == line.end
            && line.end == line.next
            && line.end > line.start
            && li + 1 < self.lines.len();
        (
            offset,
            if upstream {
                CaretAffinity::Upstream
            } else {
                CaretAffinity::Downstream
            },
        )
    }

    /// One rectangle per line the range touches, each as tall as its line; a selection that goes
    /// on past a line's end covers its hanging spaces and a space's width for the break.
    pub fn selection_rects(&self, range: TextRange) -> Vec<Rect> {
        let mut rects = Vec::new();
        let n = self.len();
        let a = range.start.min(range.end).min(n);
        let b = range.start.max(range.end).min(n);
        if a >= b {
            return rects;
        }
        for (li, line) in self.lines.iter().enumerate() {
            let last = li + 1 == self.lines.len();
            if b <= line.start {
                break;
            }
            if !last && a >= line.next {
                continue;
            }
            let runs = self.visual_runs(li);
            if !runs.is_empty() {
                for r in runs {
                    let (from, to) = (a.max(r.start), b.min(r.end));
                    if from >= to {
                        continue;
                    }
                    let (p, q) = (self.run_x(r, from), self.run_x(r, to));
                    rects.push(Rect::from_ltrb(
                        p.min(q),
                        line.top,
                        p.max(q),
                        line.top + line.height,
                    ));
                }
                if b > line.end && line.next > line.end {
                    let x = line.x + line.width;
                    rects.push(Rect::from_ltrb(
                        x,
                        line.top,
                        x + self.break_widths[li],
                        line.top + line.height,
                    ));
                }
                continue;
            }
            let origin = self.x(line.start) - line.x;
            let x0 = self.x(a.clamp(line.start, line.end)) - origin;
            let x1 = if b > line.end {
                self.x(line.end) - origin
                    + if line.next > line.end {
                        self.break_widths[li]
                    } else {
                        0.0
                    }
            } else {
                self.x(b) - origin
            };
            rects.push(Rect::from_ltrb(
                x0,
                line.top,
                x0.max(x1),
                line.top + line.height,
            ));
        }
        rects
    }

    /// One rectangle per line the range shows something on, around its glyphs: x from the caret
    /// at its start to the caret at its end there (no hanging spaces at a wrap, nothing for a
    /// line break), y from the baseline up by the ascent and down by the descent of the range's
    /// runs on that line (their own fonts' or inline boxes', the tallest). Pieces narrower than
    /// half a pixel are left out. What a background shape is drawn around.
    pub fn glyph_rects(&self, range: TextRange) -> Vec<LineRect> {
        let mut rects = Vec::new();
        let n = self.len();
        let a = range.start.min(range.end).min(n);
        let b = range.start.max(range.end).min(n);
        if a >= b {
            return rects;
        }
        for (li, line) in self.lines.iter().enumerate() {
            if b <= line.start {
                break;
            }
            let from = a.max(line.start);
            let to = b.min(line.end);
            if from >= to {
                continue;
            }
            let extent = |from: usize, to: usize| {
                let (mut ascent, mut descent) = (0.0f32, 0.0f32);
                let first = self.runs.partition_point(|r| r.end <= from);
                for run in self.runs[first..].iter().take_while(|r| r.start < to) {
                    ascent = ascent.max(run.ascent);
                    descent = descent.max(run.descent);
                }
                (ascent, descent)
            };
            let runs = self.visual_runs(li);
            if !runs.is_empty() {
                for r in runs {
                    let (f, t) = (from.max(r.start), to.min(r.end));
                    if f >= t {
                        continue;
                    }
                    let (p, q) = (self.run_x(r, f), self.run_x(r, t));
                    if (q - p).abs() < 0.5 {
                        continue;
                    }
                    let (ascent, descent) = extent(f, t);
                    rects.push(LineRect {
                        line: li,
                        rect: Rect::from_ltrb(
                            p.min(q),
                            line.baseline - ascent,
                            p.max(q),
                            line.baseline + descent,
                        ),
                    });
                }
                continue;
            }
            let origin = self.x(line.start) - line.x;
            let x0 = self.x(from) - origin;
            // Hanging spaces at a wrap are not shown: the piece ends at the line's visible end.
            let x1 = (self.x(to) - origin).min(line.x + line.width);
            if x1 - x0 < 0.5 {
                continue;
            }
            let (ascent, descent) = extent(from, to);
            rects.push(LineRect {
                line: li,
                rect: Rect::from_ltrb(x0, line.baseline - ascent, x1, line.baseline + descent),
            });
        }
        rects
    }

    /// The next caret stop: the next grapheme boundary, an inline box one cluster (its offsets
    /// inside are skipped). `offset` inside a box moves to its end.
    pub fn next_caret_stop(&self, offset: usize) -> usize {
        let n = self.len();
        if offset >= n {
            return n;
        }
        // The first box that ends after the offset: the offset is in it (its end is the stop),
        // or the next grapheme boundary stops at its start.
        let i = self.inline_boxes.partition_point(|b| b.end <= offset);
        let next = next_grapheme_boundary(&self.text, offset);
        match self.inline_boxes.get(i) {
            Some(b) if b.start <= offset => b.end,
            Some(b) => next.min(b.start),
            None => next,
        }
    }

    /// The previous caret stop; `offset` inside a box moves to its start.
    pub fn previous_caret_stop(&self, offset: usize) -> usize {
        let offset = offset.min(self.len());
        if offset == 0 {
            return 0;
        }
        // The last box that starts before the offset: the offset is in it or at its end (its start
        // is the stop), or the previous grapheme boundary stops at its end.
        let i = self.inline_boxes.partition_point(|b| b.start < offset);
        if i > 0 {
            let b = &self.inline_boxes[i - 1];
            if b.end >= offset {
                return b.start;
            }
            return previous_grapheme_boundary(&self.text, offset).max(b.end);
        }
        previous_grapheme_boundary(&self.text, offset)
    }

    /// The offset on the line above at the same x (keyboard ↑); none on the first line.
    pub fn offset_above(&self, offset: usize, x: f32) -> Option<usize> {
        let li = self.line_index(offset, CaretAffinity::Downstream);
        (li > 0).then(|| self.nearest(li - 1, x, false))
    }

    /// The offset on the line below at the same x (keyboard ↓); none on the last line.
    pub fn offset_below(&self, offset: usize, x: f32) -> Option<usize> {
        let li = self.line_index(offset, CaretAffinity::Downstream);
        (li + 1 < self.lines.len()).then(|| self.nearest(li + 1, x, false))
    }
}
