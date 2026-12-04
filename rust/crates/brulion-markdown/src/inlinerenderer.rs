//! InlineRenderer (`inlinerenderer.h`): renders a block body (inline Markdown of the Brulion
//! dialect, docs/SYNTAX.md) to the Qt rich-text HTML subset shown by QML
//! `Text { textFormat: Text.RichText }` — byte for byte the C++'s HTML for the same input.
//!
//! # Security
//!
//! Notes come from anywhere, so everything that is not recognised syntax is escaped — raw HTML
//! in a note is shown as text, never interpreted. The output only contains `<b>`, `<i>`, `<s>`,
//! `<code>`, `<sup>`, `<sub>`, `<br/>`, `<span style>`, `<a href>` (and `<a name>` for a page's
//! app icon), `<pre>` and `<hr/>` ([`InlineRenderer::render_block`]), with attribute values built
//! by the renderer (colours through a character filter, hrefs escaped); a `<mark>` of the note is
//! a span tinted with one of the fixed highlight colours ([`crate::highlight`]), never its CSS. No
//! `<img>` is ever emitted (embeds and images become placeholder links), so rendering never loads
//! anything. Formulas are [`crate::render_math`]'s escaped rich text.
//!
//! # Links (handled by the view's link activation)
//!
//! | href | what |
//! |---|---|
//! | `page:<target>[#<heading> \| #^<id>]` | wiki links, embeds, relative Markdown links (percent-encoded as written) |
//! | `part:<k>:<target>` | parent part k of a page link's target ([`RenderContext::resolve_link_part`]) |
//! | `tag:<name>` | `#tags` (percent-encoded, without '#'); `#a/b` is one chip of two links |
//! | `block:<id>` | `((id))` block references and `!((id))` block embeds |
//! | `ext:<url>` | http(s), mailto and brulion URLs only (other schemes stay text) |
//! | `task:toggle` | the leading task checkbox ([`RenderContext::task_checkbox`]) |
//! | `reminder:<from>-<to>` | a ⏰ / ⏰! / (@…) chip: the token's range in the text given to render |
//! | `date:` / `recur:` / `prio:` / `day:` `<from>-<to>` | menus on chips and day links ([`RenderContext::date_links`], [`RenderContext::day_links`]) |
//! | `macro:<from>-<to>`, `encrypted:<from>-<to>` | a macro's placeholder, an encrypted fragment's chip |
//! | `taskdep:<id>` | a `⛔ id` chip ([`RenderContext::task_dependency`]) |
//!
//! # Positions
//!
//! The `<from>-<to>` ranges written into hrefs (`reminder:`, `date:`, `recur:`, `prio:`, `day:`,
//! `macro:`, `encrypted:`) are **UTF-16 units** of the text given to [`InlineRenderer::render`]
//! (the body given to [`InlineRenderer::render_block`]), exactly as the C++ writes them, so that
//! the HTML is identical; a consumer converts them to byte offsets with `brulion-text-offsets`.
//! Every other position is a byte offset (R5): [`InlineRenderer::link_url_at`]'s `position`, the
//! anchors of [`TracedHtml`] (HTML bytes, source bytes) and the source map of [`RenderedText`].
//!
//! # Differences from the C++ (pinned by `tests/render_differences.rs`)
//!
//! The HTML is the C++'s byte for byte (checked against the C++ on 300 000 generated inputs),
//! except:
//!
//! * Atoms (rendered constructs) of exactly the same range keep the order they were found in
//!   (a hidden line before a link spanning that whole line: the line stays hidden). The C++'s
//!   `std::ranges::sort` is not stable: with more than 16 atoms (libstdc++'s introsort) a tie can
//!   go either way, and it differs between standard libraries.
//!
//! Positions and the source map ([`InlineRenderer::render_traced`], [`RenderedText::source`]):
//!
//! * Byte positions (above), except the hrefs' UTF-16 ranges.
//! * A U+00A0 the renderer writes for a space (after a one-letter word) has an anchor of its own
//!   (two bytes shown for one in the source), so the text around it maps character by character;
//!   the C++ has one segment for the stretch.
//! * A quote's or a callout's bullet "•" (three bytes for a one-byte marker) maps to the marker
//!   and the space after it to the blank after the marker (the C++: "• " onto the two units after
//!   the indentation); a marker ending its line: "• " maps to the marker alone (the C++ maps the
//!   space onto the line break, or past the end of the body).
//! * A callout's title made of its type (`> [!warning]` without a title: "Warning") maps to the
//!   type as written in the header, as a whole (the C++ maps it onto the text after the header).
//! * `InlineRenderer::setRenderObserver` (a test hook of the C++) is not ported: the Rust tests
//!   call the parity check themselves (`tests/render_common`).

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use brulion_dates::{
    Date, UiLocale, format_date_short, format_human, format_recurrence, repeater_to_rule,
};
use brulion_text::split_lines;
use brulion_text::{FindOptions, find_matches};
use brulion_util::strings::utf16_len;
use brulion_util::unicode::{is_letter_or_number, is_punct, to_lower, to_upper};
use jiff::civil::DateTime;
use unicode_properties::{GeneralCategory, GeneralCategoryGroup, UnicodeGeneralCategory};
use unicode_segmentation::UnicodeSegmentation;

use crate::blockclipboard::strip_inline_markup;
use crate::cloze::find_clozes;
use crate::encrypted::{
    EncryptedSpan, encrypted_fragment_at, find_encrypted_fragments, may_contain_encrypted,
};
use crate::highlight::{HighlightColor, find_mark_pairs, highlight_tint};
use crate::inlines::{
    InlineItem, InlineKind, LinkPartTargetKind, WikiParts, has_url_scheme, lex_inline,
    lex_inline_outside_math, link_path_parts,
};
use crate::journal::journal_date_from_link_target;
use crate::lines::{
    InlineSpanKind, MaskOptions, indent_of, inline_spans, is_ascii_punct, is_drawer_end,
    is_drawer_start, is_line_break, is_space_or_tab, mask_inline, quote_prefix_of, trim_end_blanks,
};
use crate::logbook::format_spent_time;
use crate::macros::{MacroPieceKind, MacroSpan, MacroView, MacroViewState, find_macros};
use crate::math::find_math_spans;
use crate::mathrender::render_math;
use crate::pagelook::{PageIcon, PageIconKind};
use crate::properties::match_property_line;
use crate::renderedtext::{HtmlSourceAnchor, RenderedText, TracedHtml, rendered_text_from_html};
use crate::structure::{match_atx_heading, match_callout_header, match_list_marker};
use crate::tasks::{is_open_status, match_task_marker_masked};
use crate::tokenedit::recurrence_prefix;
use crate::tokens::{Token, TokenKind, block_id_at_end, find_tokens, reminder_chip_label};
use crate::types::{BlockKind, TaskStatus, VaultConfig};

/// Text and background colour of a chip: CSS colour strings accepted by Qt rich text
/// ("#AARRGGBB", "#RRGGBB").
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChipColors {
    pub foreground: String,
    pub background: String,
}

impl ChipColors {
    pub fn new(foreground: impl Into<String>, background: impl Into<String>) -> Self {
        ChipColors {
            foreground: foreground.into(),
            background: background.into(),
        }
    }
}

/// Colours used by the renderer (defaults: the light theme of docs/UI.md / Theme.qml).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    pub link: String,
    /// Links to pages that do not exist yet.
    pub unresolved: String,
    /// Property keys, Obsidian Tasks ids.
    pub muted: String,
    pub code_background: String,
    /// `==highlight==`.
    pub highlight_background: String,
    pub tag: ChipColors,
    pub due: ChipColors,
    pub overdue: ChipColors,
    pub scheduled: ChipColors,
    pub reminder: ChipColors,
    pub alarm: ChipColors,
    pub recurrence: ChipColors,
    pub done: ChipColors,
    pub neutral: ChipColors,
}

impl Default for Palette {
    fn default() -> Self {
        Palette {
            link: "#2c6aa3".into(),
            unresolved: "#7a5ea3".into(),
            muted: "#535a6a".into(),
            code_background: "#f3eee2".into(),
            highlight_background: "#61f2b33d".into(),
            tag: ChipColors::new("#2b5f8f", "#299fc3e6"),
            due: ChipColors::new("#2b5f8f", "#299fc3e6"),
            overdue: ChipColors::new("#b23c31", "#1fe2574c"),
            scheduled: ChipColors::new("#6a4f93", "#1f7a5ea3"),
            reminder: ChipColors::new("#7a4f00", "#3df2b33d"),
            alarm: ChipColors::new("#1f2430", "#f2b33d"),
            recurrence: ChipColors::new("#2a6e44", "#1f3f8f5a"),
            done: ChipColors::new("#535a6a", "#0f1f2430"),
            neutral: ChipColors::new("#535a6a", "#0f1f2430"),
        }
    }
}

/// A `⛔ id` as the renderer shows it ([`RenderContext::task_dependency`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaskDependencyView {
    /// Plain text of the task carrying `🆔 id` (the first one).
    pub text: String,
    /// It is not done or cancelled: it blocks.
    pub open: bool,
}

/// What [`RenderContext::inline_calc`] gives for an expression it cannot evaluate.
pub const INLINE_CALC_ERROR: &str = "#ERR";

/// What an inline Dataview query shows ([`RenderContext::inline_query`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InlineQueryView {
    /// The value as inline Markdown (rendered like the block's text without inline calculations
    /// and queries; plain text in a chip, as a calculation's result); "" with an error.
    pub markdown: String,
    /// The value as plain text (the chip's).
    pub text: String,
    /// Why it has no value: a muted error chip; "" for a value.
    pub error: String,
}

/// A callback of [`RenderContext`] taking a string (shared: a context is cloned for nested
/// renderings).
pub type Callback<'a, R> = Rc<dyn Fn(&str) -> R + 'a>;
/// A callback of [`RenderContext`] taking two strings.
pub type Callback2<'a, R> = Rc<dyn Fn(&str, &str) -> R + 'a>;
/// [`RenderContext::macro_view`].
pub type MacroCallback<'a> = Rc<dyn Fn(&MacroSpan) -> MacroView + 'a>;
/// [`RenderContext::resolve_link_part`].
pub type LinkPartCallback<'a> = Rc<dyn Fn(&str, usize) -> LinkPartTargetKind + 'a>;

/// Everything the renderer needs besides the text. All callbacks are optional (see the C++
/// header for each one's full contract).
#[derive(Clone)]
pub struct RenderContext<'a> {
    /// Page link target (as written) → resolved vault path, `None` when the page does not exist
    /// (the link gets [`Palette::unresolved`]). Unset: all resolved.
    pub resolve_page: Option<Callback<'a, Option<String>>>,
    /// Block id → the referenced block's text (shown escaped), `None` when unknown.
    pub block_text: Option<Callback<'a, Option<String>>>,
    /// `[[target#^id]]` → the text of the block that link leads to (`target` "" for the page
    /// being rendered); `None` when unknown.
    pub linked_block_text: Option<Callback2<'a, Option<String>>>,
    /// Task dependencies: the task carrying `🆔 id`, `None` when no task has it. Unset: `⛔ a,b`
    /// as muted text.
    pub task_dependency: Option<Callback<'a, Option<TaskDependencyView>>>,
    /// Inline calculation `= expr` → result text ([`INLINE_CALC_ERROR`] when it cannot be
    /// evaluated); an empty result shows the code as written.
    pub inline_calc: Option<Callback<'a, String>>,
    /// Inline Dataview query `= expr`, asked only when `inline_calc` gave no value.
    pub inline_query: Option<Callback<'a, Option<InlineQueryView>>>,
    /// A macro of an extension (`RenderContext::macro` of the C++) → what it shows. Unset: the
    /// macro as written.
    pub macro_view: Option<MacroCallback<'a>>,
    /// Text shown for a wiki link or page embed without an alias, from its target as written
    /// ([`journal_link_title`]); `None` / unset: the target as written.
    pub link_title: Option<Callback<'a, Option<String>>>,
    /// For "dziś"/"jutro" and overdue due dates (`None`: absolute dates).
    pub today: Option<Date>,
    pub locale: UiLocale,
    pub palette: Palette,
    /// Render a leading task marker as a clickable `task:toggle` glyph; false: hidden.
    pub task_checkbox: bool,
    /// Embedded pages, sections and blocks are shown by the caller: their syntax is hidden.
    pub hide_transclusions: bool,
    /// Date, recurrence and priority chips are `date:` / `recur:` / `prio:` links naming their
    /// token's range.
    pub date_links: bool,
    /// Wiki links to a daily note are `day:<from>-<to>` links.
    pub day_links: bool,
    /// The icon of the page a link leads to (its target as written).
    pub page_icon: Option<Callback<'a, PageIcon>>,
    /// The vault's journal settings for `day_links`.
    pub journal_config: VaultConfig,
    /// What parent part `part` (1-based) of the link target `target` opens. Set: a wiki link
    /// without display text whose target splits is shown as one link per path part.
    pub resolve_link_part: Option<LinkPartCallback<'a>>,
}

impl Default for RenderContext<'_> {
    fn default() -> Self {
        RenderContext {
            resolve_page: None,
            block_text: None,
            linked_block_text: None,
            task_dependency: None,
            inline_calc: None,
            inline_query: None,
            macro_view: None,
            link_title: None,
            today: None,
            locale: UiLocale::Polish,
            palette: Palette::default(),
            task_checkbox: true,
            hide_transclusions: false,
            date_links: false,
            day_links: false,
            page_icon: None,
            journal_config: VaultConfig::default(),
            resolve_link_part: None,
        }
    }
}

impl fmt::Debug for RenderContext<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenderContext")
            .field("resolve_page", &self.resolve_page.is_some())
            .field("block_text", &self.block_text.is_some())
            .field("linked_block_text", &self.linked_block_text.is_some())
            .field("task_dependency", &self.task_dependency.is_some())
            .field("inline_calc", &self.inline_calc.is_some())
            .field("inline_query", &self.inline_query.is_some())
            .field("macro_view", &self.macro_view.is_some())
            .field("link_title", &self.link_title.is_some())
            .field("today", &self.today)
            .field("locale", &self.locale)
            .field("palette", &self.palette)
            .field("task_checkbox", &self.task_checkbox)
            .field("hide_transclusions", &self.hide_transclusions)
            .field("date_links", &self.date_links)
            .field("day_links", &self.day_links)
            .field("page_icon", &self.page_icon.is_some())
            .field("journal_config", &self.journal_config)
            .field("resolve_link_part", &self.resolve_link_part.is_some())
            .finish()
    }
}

/// Labels of links are rendered with the inline renderer again; deeper nesting is text.
const MAX_DEPTH: usize = 2;
/// The block's text a `[[Page#^id]]` link shows after the page name, at most (UTF-16 units).
const MAX_BLOCK_LINK_TEXT: usize = 60;
/// The task's text a `⛔ id` chip shows, at most (UTF-16 units).
const MAX_DEPENDENCY_TEXT: usize = 40;
/// Chips up to this many UTF-16 units never wrap.
const MAX_UNBREAKABLE_CHIP: usize = 32;

// --- Qt helpers -------------------------------------------------------------------------------

/// `QString::toHtmlEscaped`: & < > " escaped.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    push_esc(&mut out, s);
    out
}

fn push_esc(out: &mut String, s: &str) {
    let mut last = 0;
    for (i, b) in s.bytes().enumerate() {
        let rep = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            _ => continue,
        };
        out.push_str(&s[last..i]);
        out.push_str(rep);
        last = i + 1;
    }
    out.push_str(&s[last..]);
}

/// `QString::simplified`: trimmed, every run of white space one space.
fn simplified(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// `QUrl::toPercentEncoding`: UTF-8, everything but ALPHA DIGIT `-._~` as `%XX`.
fn percent_encoded(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[usize::from(b >> 4)] as char);
            out.push(HEX[usize::from(b & 15)] as char);
        }
    }
    out
}

/// `QUrl::fromPercentEncoding`: a `%` and the two bytes after it are one byte, then UTF-8 (lossy).
fn percent_decoded(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    // (An invalid digit counts as −1, as Qt's does: such an escape is a byte ≥ 0xF0 that UTF-8
    // rejects.)
    let hex = |c: u8| (c as char).to_digit(16).map_or(-1, |d| d as i32);
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            out.push(((hex(b[i + 1]) << 4) | hex(b[i + 2])) as u8);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A character as one QChar sees it: an astral character is a surrogate pair in the C++, whose
/// units are no letter, space or punctuation — `None` stands for such a unit.
#[inline]
fn bmp(c: char) -> Option<char> {
    ((c as u32) <= 0xFFFF).then_some(c)
}

/// `QChar::isPunct() || QChar::isSymbol()`.
fn is_punctuation(c: char) -> bool {
    bmp(c)
        .is_some_and(|c| is_punct(c) || c.general_category_group() == GeneralCategoryGroup::Symbol)
}

/// `QChar::isSpace()`.
fn is_space(c: char) -> bool {
    c.is_whitespace()
}

/// An opening bracket or quote (Ps, Pi, '"', '\'').
fn is_opening(c: char) -> bool {
    bmp(c).is_some_and(|c| {
        matches!(
            c.general_category(),
            GeneralCategory::OpenPunctuation | GeneralCategory::InitialPunctuation
        ) || c == '"'
            || c == '\''
    })
}

/// The character starting at byte `i` (`None` at the end).
#[inline]
fn char_at(s: &str, i: usize) -> Option<char> {
    s.get(i..).and_then(|r| r.chars().next())
}

/// The character ending at byte `i`.
#[inline]
fn char_before(s: &str, i: usize) -> Option<char> {
    s.get(..i).and_then(|r| r.chars().next_back())
}

/// `text` cut to at most `max` UTF-16 units with "…" — never inside a character (a grapheme).
fn elided(text: &str, max: usize) -> String {
    if utf16_len(text) <= max {
        return text.to_string();
    }
    let target = max.saturating_sub(1);
    let mut cut = 0;
    let mut units = 0;
    let mut last = 0;
    for b in qt_grapheme_boundaries(text) {
        units += utf16_len(&text[last..b]);
        last = b;
        if units > target {
            break;
        }
        cut = b;
    }
    let mut out = text[..cut].trim().to_string();
    out.push('…');
    out
}

fn is_regional_indicator(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

/// Extended_Pictographic (UAX #29), read off the grapheme rules (as `crate::pagelook` does).
fn is_extended_pictographic(c: char) -> bool {
    let mut buf = [0u8; 4];
    let c = c.encode_utf8(&mut buf);
    format!("{c}\u{200D}{c}").graphemes(true).count() == 1
        && format!("a{c}").graphemes(true).count() == 2
}

/// The grapheme boundaries of `text` as `QTextBoundaryFinder` finds them (byte offsets, the end
/// included): UAX #29, except that a run of regional indicators right after an
/// Extended_Pictographic character pairs from its second one — Qt's state machine leaves GB12/13
/// out there: "😀🇵🇱🇩🇪" is 😀, 🇵, 🇱🇩, 🇪.
fn qt_grapheme_boundaries(text: &str) -> Vec<usize> {
    let mut out: Vec<usize> = text
        .grapheme_indices(true)
        .map(|(i, _)| i)
        .skip(1)
        .collect();
    out.push(text.len());
    if !text.chars().any(is_regional_indicator) {
        return out;
    }
    // The runs of regional indicators after a pictograph: [start, end).
    let mut runs = Vec::new();
    let mut prev: Option<char> = None;
    let mut run: Option<(usize, bool)> = None;
    for (i, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), '\0')))
    {
        if is_regional_indicator(c) {
            if run.is_none() {
                run = Some((i, prev.is_some_and(is_extended_pictographic)));
            }
        } else if let Some((start, after_pictograph)) = run.take()
            && after_pictograph
        {
            runs.push((start, i));
        }
        prev = Some(c);
    }
    for &(start, end) in &runs {
        // (A regional indicator is four bytes.)
        out.retain(|&b| b <= start || b >= end);
        out.extend((start + 4..end).step_by(8));
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// UTF-16 offsets of byte offsets of one text, asked mostly in increasing order (amortised
/// linear: it restarts from the start only when asked for an earlier position).
struct Utf16Cursor<'t> {
    text: &'t str,
    at: Cell<(usize, usize)>,
}

impl<'t> Utf16Cursor<'t> {
    fn new(text: &'t str) -> Self {
        Utf16Cursor {
            text,
            at: Cell::new((0, 0)),
        }
    }

    fn units(&self, byte: usize) -> usize {
        let byte = byte.min(self.text.len());
        let (mut b, mut u) = self.at.get();
        if byte < b {
            (b, u) = (0, 0);
        }
        for c in self.text[b..].chars() {
            if b >= byte {
                break;
            }
            b += c.len_utf8();
            u += c.len_utf16();
        }
        self.at.set((b, u));
        u
    }
}

// --- HTML pieces ------------------------------------------------------------------------------

/// A colour from the palette, restricted to characters of CSS colour values.
fn safe_color(c: &str) -> String {
    c.chars()
        .filter(|&ch| {
            bmp(ch).is_some_and(is_letter_or_number)
                || matches!(ch, '#' | '(' | ')' | ',' | '.' | '%' | ' ')
        })
        .collect()
}

/// Escaped chip text: spaces as `&nbsp;` in a short chip; a long one may wrap between words.
fn chip_text(text: &str) -> String {
    if utf16_len(text) <= MAX_UNBREAKABLE_CHIP {
        return esc(text).replace(' ', "&nbsp;");
    }
    let mut out = String::new();
    let words: Vec<&str> = text.split(' ').collect();
    for (k, word) in words.iter().enumerate() {
        push_esc(&mut out, word);
        if k + 1 < words.len() {
            out.push_str(if k == 0 || utf16_len(word) <= 2 {
                "&nbsp;"
            } else {
                " "
            });
        }
    }
    out
}

fn chip_style(c: &ChipColors) -> String {
    format!(
        "background-color:{};color:{}",
        safe_color(&c.background),
        safe_color(&c.foreground)
    )
}

fn chip(c: &ChipColors, text: &str) -> String {
    format!(
        "<span style=\"{}\">&nbsp;{}&nbsp;</span>",
        chip_style(c),
        chip_text(text)
    )
}

/// A clickable chip: the `<span>` chip inside an anchor without decoration.
fn link_chip(href: &str, c: &ChipColors, text: &str) -> String {
    format!(
        "<a href=\"{}\" style=\"text-decoration:none\">{}</a>",
        esc(href),
        chip(c, text)
    )
}

fn link(href: &str, color: &str, label_html: &str) -> String {
    format!(
        "<a href=\"{}\" style=\"color:{};text-decoration:none\">{}</a>",
        esc(href),
        safe_color(color),
        label_html
    )
}

fn muted(p: &Palette, html: &str) -> String {
    format!(
        "<span style=\"color:{}\">{}</span>",
        safe_color(&p.muted),
        html
    )
}

/// A page's icon in front of a link to it: an emoji as text, an app icon as an anchor named
/// `brulion-icon:<name>` holding three no-break spaces.
fn icon_link(href: &str, color: &str, icon: &PageIcon) -> String {
    match icon.kind {
        PageIconKind::None => String::new(),
        PageIconKind::Emoji => link(href, color, &esc(&icon.name)) + "&nbsp;",
        PageIconKind::App => format!(
            "<a href=\"{}\" name=\"brulion-icon:{}\" style=\"color:{};text-decoration:none;background-color:transparent\">&nbsp;&nbsp;&nbsp;</a>&nbsp;",
            esc(href),
            esc(&icon.name),
            safe_color(color)
        ),
    }
}

/// Text outside atoms: escaped, line breaks as `<br/>`.
fn escape_text(s: &str) -> String {
    let mut out = esc(s);
    if out.contains('\r') {
        out = out.replace("\r\n", "\n").replace('\r', "\n");
    }
    out.replace('\n', "<br/>")
}

/// The `ext:` href of an http(s), mailto or brulion URL; "" for other schemes.
fn external_href(url: &str) -> String {
    let colon = match url.find(':') {
        Some(c) if c > 0 => c,
        _ => return String::new(),
    };
    let scheme = to_lower(&url[..colon]);
    if !matches!(
        scheme.as_str(),
        "http" | "https" | "mailto" | "brulion" | "web+brulion"
    ) {
        return String::new();
    }
    format!("ext:{}", url.replace(' ', "%20"))
}

fn fragment(heading: &str, block_id: &str) -> String {
    if !heading.is_empty() {
        format!("#{}", percent_encoded(heading))
    } else if !block_id.is_empty() {
        format!("#^{}", percent_encoded(block_id))
    } else {
        String::new()
    }
}

fn page_href(target: &str, heading: &str, block_id: &str) -> String {
    format!(
        "page:{}{}",
        percent_encoded(target),
        fragment(heading, block_id)
    )
}

fn tag_href(name: &str) -> String {
    format!("tag:{}", percent_encoded(name))
}

/// What a page link without an alias shows of its target ([`RenderContext::link_title`]).
fn shown_target(ctx: &RenderContext<'_>, target: &str) -> String {
    match &ctx.link_title {
        Some(title) if !target.is_empty() => title(target).unwrap_or_else(|| target.to_string()),
        _ => target.to_string(),
    }
}

/// A wiki link to a day of the journal is a `day:` link with `day_links`; a fragment keeps it a
/// page link.
fn is_day_link(ctx: &RenderContext<'_>, w: &WikiParts) -> bool {
    ctx.day_links
        && w.heading.is_empty()
        && w.block_id.is_empty()
        && journal_date_from_link_target(&w.target, &ctx.journal_config).is_some()
}

fn task_glyph(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Todo => "☐",
        TaskStatus::Doing => "◐",
        TaskStatus::Done => "☑",
        TaskStatus::Cancelled => "☒",
        TaskStatus::Deferred => "▷",
    }
}

/// What a macro shows: its pieces, or a placeholder (`href` "": none).
fn macro_html(
    view: &MacroView,
    span: &MacroSpan,
    pal: &Palette,
    locale: UiLocale,
    href: &str,
    resolve_page: &Option<Callback<'_, Option<String>>>,
) -> String {
    let english = locale == UiLocale::English;
    // (A word joiner after the slash: a line never breaks inside "extension/name".)
    let name = format!("{}/\u{2060}{}", span.extension, span.name);
    let placeholder = |c: &ChipColors, text: &str| {
        if href.is_empty() {
            chip(c, text)
        } else {
            link_chip(href, c, text)
        }
    };
    match view.state {
        MacroViewState::Ok => {}
        MacroViewState::Pending => return muted(pal, "…"),
        MacroViewState::Unapproved => {
            let what = if english { "run?" } else { "uruchomić?" };
            return placeholder(&pal.reminder, &format!("🔒 {name} · {what}"));
        }
        MacroViewState::Off => {
            let what = if english { "off" } else { "wyłączone" };
            return placeholder(&pal.neutral, &format!("{name} · {what}"));
        }
        MacroViewState::Unknown => return placeholder(&pal.neutral, &format!("{name}?")),
        MacroViewState::Error => {
            return placeholder(
                &pal.overdue,
                &format!("{name}: {}", elided(&simplified(&view.message), 60)),
            );
        }
        MacroViewState::TooMany => {
            return placeholder(&pal.neutral, &format!("… {}", view.message));
        }
    }
    let mut html = String::new();
    for p in &view.pieces {
        let piece = match p.kind {
            MacroPieceKind::Text => {
                let text = esc(&p.text).replace('\n', " ");
                let color = match p.tone.as_str() {
                    "muted" => pal.muted.as_str(),
                    "success" => pal.recurrence.foreground.as_str(),
                    "danger" => pal.overdue.foreground.as_str(),
                    "accent" => pal.link.as_str(),
                    _ => "",
                };
                if color.is_empty() {
                    text
                } else {
                    format!("<span style=\"color:{}\">{text}</span>", safe_color(color))
                }
            }
            MacroPieceKind::Link => {
                let resolved =
                    p.page.is_empty() || resolve_page.as_ref().is_none_or(|r| r(&p.page).is_some());
                link(
                    &format!("page:{}", percent_encoded(&p.page)),
                    if resolved { &pal.link } else { &pal.unresolved },
                    &esc(if p.text.is_empty() { &p.page } else { &p.text }),
                )
            }
            MacroPieceKind::Code => format!(
                "<code style=\"background-color:{}\">{}</code>",
                safe_color(&pal.code_background),
                esc(&p.text)
            ),
        };
        if p.bold {
            html.push_str("<b>");
            html.push_str(&piece);
            html.push_str("</b>");
        } else {
            html.push_str(&piece);
        }
    }
    if html.is_empty() {
        muted(pal, "—")
    } else {
        html
    }
}

/// The links naming a range of a text (`<a href="reminder:…">…</a>` and the other range
/// schemes) replaced by their content: what the C++ does with
/// `<a href="(?:reminder|encrypted|task|date|recur|prio|macro|day):[^"]*"[^>]*>(.*?)</a>`.
fn strip_range_links(html: &str) -> String {
    const OPEN: &str = "<a href=\"";
    const SCHEMES: [&str; 8] = [
        "reminder:",
        "encrypted:",
        "task:",
        "date:",
        "recur:",
        "prio:",
        "macro:",
        "day:",
    ];
    let mut out = String::with_capacity(html.len());
    let mut done = 0;
    let mut from = 0;
    while let Some(found) = html[from..].find(OPEN) {
        let at = from + found;
        from = at + 1;
        let rest = &html[at + OPEN.len()..];
        let Some(scheme) = SCHEMES.iter().find(|s| rest.starts_with(**s)) else {
            continue;
        };
        let after_scheme = at + OPEN.len() + scheme.len();
        let Some(quote) = html[after_scheme..].find('"') else {
            continue;
        };
        let after_quote = after_scheme + quote + 1;
        let Some(gt) = html[after_quote..].find('>') else {
            continue;
        };
        let content = after_quote + gt + 1;
        // (.*?)</a>: the first "</a>" with no line break before it.
        let Some(close) = html[content..].find("</a>") else {
            continue;
        };
        if html[content..content + close].contains('\n') {
            continue;
        }
        out.push_str(&html[done..at]);
        out.push_str(&html[content..content + close]);
        done = content + close + 4;
        from = done;
    }
    out.push_str(&html[done..]);
    out
}

// --- atoms and emphasis -----------------------------------------------------------------------

/// A rendered construct covering `from..to` of the text; an empty html hides the range.
#[derive(Debug, Clone, Default)]
struct Atom {
    from: usize,
    to: usize,
    html: String,
    /// The tags of a `<mark>` pair (or a cloze) share a number: shown only when both are kept.
    pair: Option<usize>,
    /// A footnote reference `[^1]`: its html is made once it is kept.
    footnote: bool,
    /// A link's plain label: its html range (from the atom's html start) and its range in the
    /// text, traced apart.
    inner: Option<Inner>,
}

#[derive(Debug, Clone, Copy)]
struct Inner {
    html_from: usize,
    html_to: usize,
    from: usize,
    to: usize,
}

impl Atom {
    fn new(from: usize, to: usize, html: String) -> Self {
        Atom {
            from,
            to,
            html,
            ..Atom::default()
        }
    }
}

/// A Markdown link's label shown as written: its ranges (traced apart: spell checking sees its
/// words).
fn plain_label(html: &str, label: &str, label_text: &str, item: &InlineItem) -> Option<Inner> {
    let spaced = label.replace("&nbsp;", " ").replace('\u{a0}', " ");
    if item.kind != InlineKind::Markdown
        || label_text.is_empty()
        || label_text.contains('\n')
        || spaced != esc(label_text)
        || !(html.ends_with("</a>") && html[..html.len() - 4].ends_with(label))
    {
        return None;
    }
    let html_to = html.len() - 4;
    Some(Inner {
        html_from: html_to - label.len(),
        html_to,
        from: item.md.text_from,
        to: item.md.text_to,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PieceType {
    Text,
    Html,
    Delim,
}

#[derive(Debug, Clone)]
struct Piece {
    ty: PieceType,
    from: usize,
    to: usize,
    /// Html: the atom's.
    html: String,
    /// Delim: '*', '_', '~', '='.
    ch: u8,
    remaining: usize,
    can_open: bool,
    can_close: bool,
    open_tags: String,
    close_tags: String,
    inner: Option<Inner>,
}

impl Piece {
    fn text(from: usize, to: usize) -> Self {
        Piece {
            ty: PieceType::Text,
            from,
            to,
            html: String::new(),
            ch: 0,
            remaining: 0,
            can_open: false,
            can_close: false,
            open_tags: String::new(),
            close_tags: String::new(),
            inner: None,
        }
    }
}

fn is_delim_char(c: u8) -> bool {
    matches!(c, b'*' | b'_' | b'~' | b'=')
}

/// Split the gaps between atoms into text and delimiter runs.
fn build_pieces(text: &str, atoms: Vec<Atom>) -> Vec<Piece> {
    let b = text.as_bytes();
    let mut pieces = Vec::with_capacity(atoms.len() * 2 + 1);
    // Character before / after a gap: atoms count as letters (hidden ones as white space).
    // `None`: a unit of a surrogate pair in the C++ (no space, no punctuation).
    let add_gap = |pieces: &mut Vec<Piece>, a: usize, e: usize, before: char, after: char| {
        let mut text_start = a;
        let mut i = a;
        while i < e {
            let c = b[i];
            if !is_delim_char(c) {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < e && b[j] == c {
                j += 1;
            }
            let len = j - i;
            if (c == b'~' || c == b'=') && len != 2 {
                i = j;
                continue;
            }
            if i > text_start {
                pieces.push(Piece::text(text_start, i));
            }
            let prev = if i > a {
                char_before(text, i).and_then(bmp)
            } else {
                Some(before)
            };
            let next = if j < e {
                char_at(text, j).and_then(bmp)
            } else {
                Some(after)
            };
            let prev_space = prev.is_some_and(is_space);
            let next_space = next.is_some_and(is_space);
            let prev_punct = prev.is_some_and(is_punctuation);
            let next_punct = next.is_some_and(is_punctuation);
            let left = !next_space && (!next_punct || prev_space || prev_punct);
            let right = !prev_space && (!prev_punct || next_space || next_punct);
            // Inside a word '_' opens or closes only next to punctuation (CommonMark).
            let underscore = c == b'_';
            let mut p = Piece::text(i, j);
            p.ty = PieceType::Delim;
            p.ch = c;
            p.remaining = len;
            p.can_open = left && (!underscore || !right || prev_punct);
            p.can_close = right && (!underscore || !left || next_punct);
            pieces.push(p);
            i = j;
            text_start = j;
        }
        if e > text_start {
            pieces.push(Piece::text(text_start, e));
        }
    };
    let mut pos = 0;
    let mut before = ' ';
    for atom in atoms {
        let shown = if atom.html.is_empty() { ' ' } else { 'a' };
        add_gap(&mut pieces, pos, atom.from, before, shown);
        pos = atom.to;
        before = shown;
        pieces.push(Piece {
            ty: PieceType::Html,
            from: atom.from,
            to: atom.to,
            html: atom.html,
            inner: atom.inner,
            ..Piece::text(0, 0)
        });
    }
    add_gap(&mut pieces, pos, text.len(), before, ' ');
    pieces
}

fn delim_slot(c: u8) -> usize {
    match c {
        b'*' => 0,
        b'_' => 1,
        b'~' => 2,
        _ => 3,
    }
}

/// CommonMark-style delimiter matching (without the "rule of 3"); tags nest properly. The
/// "openers bottom" per character keeps hostile input linear.
fn process_emphasis(pieces: &mut [Piece], palette: &Palette) {
    let mut openers: Vec<usize> = Vec::new();
    let mut bottom = [0usize; 4];
    for k in 0..pieces.len() {
        if pieces[k].ty != PieceType::Delim {
            continue;
        }
        if pieces[k].can_close {
            let slot = delim_slot(pieces[k].ch);
            while pieces[k].remaining > 0 {
                let ch = pieces[k].ch;
                let found = (bottom[slot]..openers.len())
                    .rev()
                    .find(|&s| pieces[openers[s]].ch == ch);
                let Some(found) = found else {
                    bottom[slot] = openers.len();
                    break;
                };
                let o = openers[found];
                let emphasis = ch == b'*' || ch == b'_';
                let use_ = if emphasis {
                    if pieces[o].remaining >= 2 && pieces[k].remaining >= 2 {
                        2
                    } else {
                        1
                    }
                } else {
                    2
                };
                let (open, close) = if emphasis {
                    if use_ == 2 {
                        ("<b>".to_string(), "</b>")
                    } else {
                        ("<i>".to_string(), "</i>")
                    }
                } else if ch == b'~' {
                    ("<s>".to_string(), "</s>")
                } else {
                    (
                        format!(
                            "<span style=\"background-color:{}\">",
                            safe_color(&palette.highlight_background)
                        ),
                        "</span>",
                    )
                };
                pieces[o].open_tags.insert_str(0, &open);
                pieces[k].close_tags.push_str(close);
                pieces[o].remaining -= use_;
                pieces[k].remaining -= use_;
                let size = found + usize::from(pieces[o].remaining > 0);
                openers.truncate(size);
                for b in &mut bottom {
                    *b = (*b).min(size);
                }
            }
        }
        if pieces[k].can_open && pieces[k].remaining > 0 {
            openers.push(k);
        }
    }
}

/// Polish typography: the space at byte `i` after a one-letter word (a, i, o, u, w, z) becomes a
/// no-break space when a word follows.
fn joins_next_word(text: &str, i: usize) -> bool {
    let b = text.as_bytes();
    if i < 1 || i + 1 >= b.len() || b[i] != b' ' {
        return false;
    }
    if !b"aiouwzAIOUWZ".contains(&b[i - 1]) {
        return false;
    }
    // A word of its own: at the start, after a space or an opening bracket / quote.
    if i >= 2 {
        let c = char_before(text, i - 1).unwrap_or(' ');
        let own = bmp(c).is_some_and(|c| is_space(c) || is_opening(c));
        if !own {
            return false;
        }
    }
    let Some(next) = char_at(text, i + 1).and_then(bmp) else {
        return false; // (a surrogate in the C++)
    };
    is_letter_or_number(next) || is_opening(next) || "*_[`!#$".contains(next)
}

/// Text piece `from..to` of `text`: escaped, line breaks as `<br/>`, no-break spaces after
/// one-letter words.
fn text_piece(text: &str, from: usize, to: usize, next_shown: bool) -> String {
    let piece = &text[from..to];
    if !piece.contains(' ') {
        return escape_text(piece);
    }
    let mut joined = String::with_capacity(piece.len() + 8);
    let mut last = from;
    for i in from..to {
        if text.as_bytes()[i] == b' ' && (i + 1 < to || next_shown) && joins_next_word(text, i) {
            joined.push_str(&text[last..i]);
            joined.push('\u{a0}');
            last = i + 1;
        }
    }
    joined.push_str(&text[last..to]);
    escape_text(&joined)
}

/// Verbatim runs of a text derived from a block body: (position in the text, position in the
/// body), in increasing order (empty: the text is the body). Byte offsets.
type SourceRuns = [(usize, usize)];

/// Position in the block body of position `p` of a text built from verbatim runs of it.
fn to_body(runs: &SourceRuns, p: usize) -> usize {
    if runs.is_empty() {
        return p;
    }
    let k = runs.partition_point(|r| r.0 <= p).saturating_sub(1);
    runs[k].1 + (p - runs[k].0)
}

/// The length of `escape_text()` of one character that is not a line break.
fn escaped_length(c: char) -> usize {
    match c {
        '&' => 5,
        '<' | '>' => 4,
        '"' => 6,
        c => c.len_utf8(),
    }
}

/// The anchors of text `from..to` of `text` written by `escape_text()` (by [`text_piece`] with
/// `joins` = its `next_shown`) at `html_at`: one per stretch without a line break inside one
/// run, one per line break (its `<br/>`).
fn trace_text(
    text: &str,
    from: usize,
    to: usize,
    html_at: usize,
    anchors: &mut Vec<HtmlSourceAnchor>,
    runs: &SourceRuns,
    joins: Option<bool>,
) {
    let run_start = |i: usize| runs.binary_search_by_key(&i, |r| r.0).is_ok();
    let mut segment = from;
    let mut segment_html = html_at;
    let mut h = html_at;
    let close = |anchors: &mut Vec<HtmlSourceAnchor>,
                 segment: usize,
                 segment_html: usize,
                 h,
                 end: usize| {
        if end > segment {
            let body = to_body(runs, segment);
            // (Verbatim: as long as in the text — but a bullet "•" for a one-byte marker ends
            // where the next run starts.)
            let next = runs.partition_point(|r| r.0 <= segment);
            let limit = runs.get(next).map_or(usize::MAX, |r| r.1);
            anchors.push(HtmlSourceAnchor {
                html_from: segment_html,
                html_to: h,
                source_from: body,
                source_to: (body + (end - segment)).min(limit),
            });
        }
    };
    let b = text.as_bytes();
    let mut i = from;
    while i < to {
        if i > segment && run_start(i) {
            close(anchors, segment, segment_html, h, i);
            segment = i;
            segment_html = h;
        }
        let c = b[i];
        if c == b'\r' || c == b'\n' {
            close(anchors, segment, segment_html, h, i);
            let length = if c == b'\r' && i + 1 < to && b[i + 1] == b'\n' {
                2
            } else {
                1
            };
            let body = to_body(runs, i);
            anchors.push(HtmlSourceAnchor {
                html_from: h,
                html_to: h + 5,
                source_from: body,
                source_to: body + length,
            });
            h += 5;
            i += length;
            segment = i;
            segment_html = h;
            continue;
        }
        let ch = char_at(text, i).unwrap_or(' ');
        if c == b' '
            && let Some(next_shown) = joins
            && (i + 1 < to || next_shown)
            && joins_next_word(text, i)
        {
            // A U+00A0 for a space: an anchor of its own (two bytes shown for one), so the text
            // around it maps character by character.
            close(anchors, segment, segment_html, h, i);
            let body = to_body(runs, i);
            anchors.push(HtmlSourceAnchor {
                html_from: h,
                html_to: h + 2,
                source_from: body,
                source_to: body + 1,
            });
            h += 2;
            i += 1;
            segment = i;
            segment_html = h;
            continue;
        } else {
            h += escaped_length(ch);
        }
        i += ch.len_utf8();
    }
    close(anchors, segment, segment_html, h, to);
}

fn assemble(
    text: &str,
    pieces: &[Piece],
    mut trace: Option<&mut Vec<HtmlSourceAnchor>>,
    runs: &SourceRuns,
) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    let anchor = |trace: &mut Option<&mut Vec<HtmlSourceAnchor>>, hf: usize, ht: usize, f, t| {
        if let Some(anchors) = trace.as_deref_mut()
            && ht > hf
        {
            anchors.push(HtmlSourceAnchor {
                html_from: hf,
                html_to: ht,
                source_from: to_body(runs, f),
                source_to: to_body(runs, t),
            });
        }
    };
    let first = trace.as_deref().map_or(0, Vec::len);
    for (k, p) in pieces.iter().enumerate() {
        match p.ty {
            PieceType::Text => {
                let next_shown = k + 1 < pieces.len()
                    && !(pieces[k + 1].ty == PieceType::Html && pieces[k + 1].html.is_empty());
                let html = text_piece(text, p.from, p.to, next_shown);
                if let Some(anchors) = trace.as_deref_mut() {
                    trace_text(
                        text,
                        p.from,
                        p.to,
                        out.len(),
                        anchors,
                        runs,
                        Some(next_shown),
                    );
                }
                out.push_str(&html);
            }
            PieceType::Html => {
                let at = out.len();
                match p.inner {
                    None => anchor(&mut trace, at, at + p.html.len(), p.from, p.to),
                    Some(inner) => {
                        anchor(&mut trace, at, at + inner.html_from, p.from, inner.from);
                        // The label as written, a U+00A0 for a space apart (as text's).
                        let label = &p.html[inner.html_from..inner.html_to];
                        let mut stretch = (inner.html_from, inner.from);
                        let mut h = inner.html_from;
                        for (k, c) in text[inner.from..inner.to].char_indices() {
                            let s = inner.from + k;
                            let nbsp = if c != ' ' {
                                0
                            } else if label[h - inner.html_from..].starts_with('\u{a0}') {
                                2
                            } else if label[h - inner.html_from..].starts_with("&nbsp;") {
                                6
                            } else {
                                0
                            };
                            if nbsp == 0 {
                                h += escaped_length(c);
                                continue;
                            }
                            anchor(&mut trace, at + stretch.0, at + h, stretch.1, s);
                            anchor(&mut trace, at + h, at + h + nbsp, s, s + 1);
                            h += nbsp;
                            stretch = (h, s + 1);
                        }
                        anchor(
                            &mut trace,
                            at + stretch.0,
                            at + inner.html_to,
                            stretch.1,
                            inner.to,
                        );
                        anchor(
                            &mut trace,
                            at + inner.html_to,
                            at + p.html.len(),
                            inner.to,
                            p.to,
                        );
                    }
                }
                out.push_str(&p.html);
            }
            PieceType::Delim => {
                let at = out.len() + p.close_tags.len();
                anchor(&mut trace, at, at + p.remaining, p.from, p.to);
                out.push_str(&p.close_tags);
                for _ in 0..p.remaining {
                    out.push(p.ch as char);
                }
                out.push_str(&p.open_tags);
            }
        }
    }
    while out.ends_with("<br/>") {
        out.truncate(out.len() - 5);
    }
    let mut start = 0;
    while out[start..].starts_with("<br/>") {
        start += 5;
    }
    if start > 0 {
        out.drain(..start);
    }
    if let Some(anchors) = trace {
        // The anchors of what the line breaks taken off the ends leave.
        let len = out.len();
        let mut kept = Vec::new();
        for a in &anchors[first..] {
            let html_from = a.html_from.saturating_sub(start).min(len);
            let html_to = a.html_to.saturating_sub(start).min(len);
            if html_to > html_from {
                kept.push(HtmlSourceAnchor {
                    html_from,
                    html_to,
                    ..*a
                });
            }
        }
        anchors.truncate(first);
        anchors.extend(kept);
    }
    out
}

// --- free functions ---------------------------------------------------------------------------

/// A [`RenderContext::link_title`] for daily notes: a link naming a day shows that date as
/// [`format_date_short`] does ("wt 13 paź"), with the year when it is not `today`'s year (`None`:
/// always), no-break spaces inside. Any other target: `None`.
pub fn journal_link_title<'a>(
    config: &VaultConfig,
    locale: UiLocale,
    today: Option<Date>,
) -> Callback<'a, Option<String>> {
    // An invalid `today`: the year is always shown (0, a year no date has).
    let year = today.map_or(0, |t| i32::from(t.year()));
    let config = config.clone();
    Rc::new(move |target: &str| {
        let day = journal_date_from_link_target(target, &config)?;
        Some(format_date_short(day, locale, Some(year)).replace(' ', "\u{a0}"))
    })
}

/// The `part:` URL of part `part` (1-based, a parent part) of the page-link target `target`.
pub fn link_part_url(target: &str, part: usize) -> String {
    format!("part:{part}:{}", percent_encoded(target))
}

/// A `part:` URL taken apart ([`parse_link_part_url`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LinkPartUrl {
    /// The link's target as written (decoded).
    pub target: String,
    /// 1 … `link_path_parts(target).len()` − 1.
    pub part: usize,
    /// `target[..parts[part − 1].to]`: "Firma", "A/B".
    pub prefix: String,
}

/// A `part:` URL taken apart. `None` for anything else and for a malformed one: no ':' after the
/// number; a number that is not 1 … 9999 written without a leading zero; a target that does not
/// split or has no such parent part.
pub fn parse_link_part_url(url: &str) -> Option<LinkPartUrl> {
    let rest = url.strip_prefix("part:")?;
    let colon = rest.find(':')?;
    if !(1..=4).contains(&colon) || rest.starts_with('0') {
        return None;
    }
    let digits = &rest[..colon];
    if !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let part: usize = digits.parse().ok()?;
    let target = percent_decoded(&rest[colon + 1..]);
    let parts = link_path_parts(&target);
    if part >= parts.len() {
        return None;
    }
    let prefix = target[..parts[part - 1].to].to_string();
    Some(LinkPartUrl {
        target,
        part,
        prefix,
    })
}

/// The time part of a task's chips without the ⏱: "1 h 05 min", "od 10:00", "25 min + od 10:00";
/// "" for none.
pub fn task_time_label(
    clocked_seconds: i64,
    clock_start: Option<DateTime>,
    locale: UiLocale,
) -> String {
    let mut time = String::new();
    if clocked_seconds > 0 {
        time = format_spent_time(clocked_seconds);
    }
    if let Some(start) = clock_start {
        let since = format!(
            "{}{:02}:{:02}",
            if locale == UiLocale::Polish {
                "od "
            } else {
                "since "
            },
            start.hour(),
            start.minute()
        );
        time = if time.is_empty() {
            since
        } else {
            format!("{time} + {since}")
        };
    }
    time
}

/// The chips shown after a task's text: its subtask progress "3/5" (the done colours once all
/// are done; none for total 0) and its clocked time "⏱ 1 h 05 min" (a running clock: "⏱ od
/// 10:00"). "" when there is nothing to show.
pub fn task_chips_html(
    done: i64,
    total: i64,
    clocked_seconds: i64,
    clock_start: Option<DateTime>,
    palette: &Palette,
    locale: UiLocale,
) -> String {
    let mut chips = Vec::new();
    if total > 0 {
        let colors = if done >= total {
            &palette.done
        } else {
            &palette.neutral
        };
        chips.push(chip(colors, &format!("{done}/{total}")));
    }
    let time = task_time_label(clocked_seconds, clock_start, locale);
    if !time.is_empty() {
        let colors = if clock_start.is_some() {
            &palette.reminder
        } else {
            &palette.neutral
        };
        chips.push(chip(colors, &format!("⏱ {time}")));
    }
    chips.join(" ")
}

/// The character an entity of rendered text at byte `at` shows and the byte after its ';'.
fn entity_at(html: &str, at: usize) -> Option<(char, usize)> {
    // The ';' within 12 UTF-16 units.
    let mut units = 0;
    let mut semicolon = None;
    for (k, c) in html[at..].char_indices() {
        if units >= 12 {
            break;
        }
        if c == ';' {
            semicolon = Some(k);
            break;
        }
        units += c.len_utf16();
    }
    let semicolon = semicolon.filter(|&s| s >= 2)?;
    let end = at + semicolon + 1;
    let name = &html[at + 1..at + semicolon];
    let named = match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{a0}'),
        _ => None,
    };
    if let Some(c) = named {
        return Some((c, end));
    }
    let number = name.strip_prefix('#')?;
    let (digits, radix) = match number.strip_prefix(['x', 'X']) {
        Some(hex) => (hex, 16),
        None => (number, 10),
    };
    let code = qt_to_uint(digits, radix)?;
    if code == 0 || code > 0x10FFFF {
        return None;
    }
    // (A lone surrogate cannot be a Rust char: such an entity stays text.)
    char::from_u32(code).map(|c| (c, end))
}

/// `QStringView::toUInt(&ok, radix)`: white space around allowed, an optional '+', digits of
/// the radix (and an optional "0x" with radix 16).
fn qt_to_uint(s: &str, radix: u32) -> Option<u32> {
    let s = s.trim();
    let s = s.strip_prefix('+').unwrap_or(s);
    let s = if radix == 16 {
        s.strip_prefix("0x")
            .or_else(|| s.strip_prefix("0X"))
            .unwrap_or(s)
    } else {
        s
    };
    if s.is_empty() || !s.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    u32::from_str_radix(s, radix).ok()
}

// --- the renderer -----------------------------------------------------------------------------

/// The renderer: [`RenderContext`] and the rendering functions.
#[derive(Debug, Clone, Default)]
pub struct InlineRenderer<'a> {
    ctx: RenderContext<'a>,
}

impl<'a> InlineRenderer<'a> {
    pub fn new(context: RenderContext<'a>) -> Self {
        InlineRenderer { ctx: context }
    }

    pub fn context(&self) -> &RenderContext<'a> {
        &self.ctx
    }

    pub fn set_context(&mut self, context: RenderContext<'a>) {
        self.ctx = context;
    }

    /// Render inline Markdown (one or more lines, e.g. a list item's body): emphasis, code,
    /// links, tags, block references, embeds (placeholders), task tokens as chips, reminders,
    /// `key:: value` with a muted key, formulas; block ids, `id::` / `collapsed::` lines, Logseq
    /// drawers and comments hidden; line breaks as `<br/>`; a no-break space after a one-letter
    /// word.
    pub fn render(&self, text: &str) -> String {
        self.render_inline(text, text, true, 0, &[], true, None)
    }

    /// Render a whole block body of the given kind (heading markers, quote prefixes and the
    /// callout header removed; code, tables, HTML and frontmatter escaped as preformatted text; a
    /// rule as `<hr/>`). Only a list item's leading `[ ]` / `TODO` is a task marker.
    pub fn render_block(&self, body: &str, kind: BlockKind) -> String {
        self.render_block_impl(body, kind, None)
    }

    /// HTML-escape plain text for rich text (& < > " escaped, line breaks as `<br/>`).
    pub fn escape(text: &str) -> String {
        escape_text(text)
    }

    /// [`Self::render`] with the source range of each piece of the HTML (byte offsets).
    pub fn render_traced(&self, text: &str) -> TracedHtml {
        let mut anchors = Vec::new();
        let html = self.render_inline(text, text, true, 0, &[], true, Some(&mut anchors));
        TracedHtml { html, anchors }
    }

    /// [`Self::render_block`] with the source range of each piece of the HTML.
    pub fn render_block_traced(&self, body: &str, kind: BlockKind) -> TracedHtml {
        let mut anchors = Vec::new();
        let html = self.render_block_impl(body, kind, Some(&mut anchors));
        TracedHtml { html, anchors }
    }

    /// [`Self::render`] as [`RenderedText`] with its source map.
    pub fn render_runs(&self, text: &str) -> RenderedText {
        let traced = self.render_traced(text);
        rendered_text_from_html(&traced.html, &traced.anchors)
    }

    /// [`Self::render_block`] as [`RenderedText`] with its source map.
    pub fn render_block_runs(&self, body: &str, kind: BlockKind) -> RenderedText {
        let traced = self.render_block_traced(body, kind);
        rendered_text_from_html(&traced.html, &traced.anchors)
    }

    /// `html` (this renderer's output) with the links whose href is `href` underlined (the
    /// hover and press feedback). "" or an href not in the text: `html` unchanged.
    pub fn with_hovered_link(html: &str, href: &str) -> String {
        if href.is_empty() {
            return html.to_string();
        }
        let open = format!("<a href=\"{}\" style=\"color:", esc(href));
        const PLAIN: &str = ";text-decoration:none\">";
        const TAG_PART: &str = ";text-decoration:none;background-color:";
        let mut out = String::new();
        let mut done = 0;
        let mut search = 0;
        while let Some(found) = html[search..].find(&open) {
            let at = search + found;
            search = at + open.len();
            let colour = at + open.len();
            let Some(semicolon) = html[colour..].find(';').map(|s| colour + s) else {
                break;
            };
            if html[colour..semicolon].contains('"') {
                continue;
            }
            let rest = &html[semicolon..];
            let part = rest.starts_with(TAG_PART);
            if !part && !rest.starts_with(PLAIN) {
                continue;
            }
            out.push_str(&html[done..semicolon]);
            out.push_str(if part {
                ";text-decoration:underline;background-color:"
            } else {
                ";text-decoration:underline\">"
            });
            done = semicolon + if part { TAG_PART.len() } else { PLAIN.len() };
        }
        if done == 0 {
            return html.to_string();
        }
        out.push_str(&html[done..]);
        out
    }

    /// `html` (this renderer's output) with each occurrence of `query` in its shown text on a
    /// tinted span (`background-color:<color>`): the find bar's highlights. Tags are never looked
    /// at, an entity counts as the character it shows, a `<br/>` is a line break; a match across
    /// inline tags gets a span per piece. Empty query or no match: `html` unchanged.
    pub fn with_find_highlight(
        html: &str,
        query: &str,
        match_case: bool,
        match_diacritics: bool,
        whole_word: bool,
        color: &str,
    ) -> String {
        if query.is_empty() {
            return html.to_string();
        }
        // The shown text and, per byte of it, where it is in the HTML (a character's first byte
        // its whole range, the others empty at its end: a match covers whole characters).
        let mut shown = String::with_capacity(html.len());
        let mut from: Vec<usize> = Vec::with_capacity(html.len());
        let mut to: Vec<usize> = Vec::with_capacity(html.len());
        let mut add = |c: char, start: usize, end: usize| {
            shown.push(c);
            from.push(start);
            to.push(end);
            for _ in 1..c.len_utf8() {
                from.push(end);
                to.push(end);
            }
        };
        let b = html.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'<' {
                let mut end = i + 1;
                let mut quote = 0u8;
                while end < b.len() {
                    let t = b[end];
                    if quote != 0 {
                        if t == quote {
                            quote = 0;
                        }
                    } else if t == b'"' || t == b'\'' {
                        quote = t;
                    } else if t == b'>' {
                        break;
                    }
                    end += 1;
                }
                let end = (end + 1).min(b.len());
                if html[i..end].starts_with("<br") {
                    add('\n', end, end);
                }
                i = end;
                continue;
            }
            if b[i] == b'&'
                && let Some((c, end)) = entity_at(html, i)
            {
                add(c, i, end);
                i = end;
                continue;
            }
            let c = char_at(html, i).unwrap_or('\0');
            add(c, i, i + c.len_utf8());
            i += c.len_utf8();
        }
        let matches = find_matches(
            &shown,
            query,
            FindOptions {
                match_case,
                match_diacritics,
                whole_word,
            },
            None,
        );
        if matches.is_empty() {
            return html.to_string();
        }
        let open = format!("<span style=\"background-color:{}\">", safe_color(color));
        let close = "</span>";
        let mut out = String::with_capacity(html.len() + matches.len() * (open.len() + 7));
        let mut done = 0;
        for m in &matches {
            // One span per piece of the HTML without a tag in between.
            let mut first = m.start;
            while first < m.end {
                let mut last = first;
                while last + 1 < m.end && to[last] == from[last + 1] {
                    last += 1;
                }
                let start = from[first];
                let end = to[last];
                if end > start {
                    out.push_str(&html[done..start]);
                    out.push_str(&open);
                    out.push_str(&html[start..end]);
                    out.push_str(close);
                    done = end;
                }
                first = last + 1;
            }
        }
        out.push_str(&html[done..]);
        out
    }

    /// The URL a click on the construct at byte `position` (0 … len) of `text` follows, as
    /// [`Self::render`] links it: `part:` for a parent part of a page link, `page:` for the rest
    /// of a wiki link, an embed, a Markdown link to a note and a link to a day; `tag:`, `block:`,
    /// `ext:` (allowed schemes only); "" outside links and in code, comments and formulas.
    /// Inclusive at both ends of a construct; the one that starts at `position` wins over one
    /// that ends there.
    pub fn link_url_at(&self, text: &str, position: usize) -> String {
        if position > text.len() {
            return String::new();
        }
        let masked = mask_inline(text, MaskOptions::default());
        let ctx = &self.ctx;
        let skip_spaces = |mut start: usize, end: usize| {
            while start < end
                && let Some(c) = char_at(text, start)
                && c.is_whitespace()
            {
                start += c.len_utf8();
            }
            start
        };
        let wiki_url = |item: &InlineItem| -> String {
            let w = &item.wiki;
            let page = page_href(&w.target, &w.heading, &w.block_id);
            if item.kind != InlineKind::Wiki
                || ctx.resolve_link_part.is_none()
                || !w.display.is_empty()
                || w.target.is_empty()
                || is_day_link(ctx, w)
                || shown_target(ctx, &w.target) != w.target
            {
                return page;
            }
            let parts = link_path_parts(&w.target);
            if parts.len() < 2 {
                return page;
            }
            let start = skip_spaces(item.from + 2, item.to);
            for (k, p) in parts[..parts.len() - 1].iter().enumerate() {
                if position >= start + p.from && position <= start + p.to {
                    return link_part_url(&w.target, k + 1);
                }
            }
            page
        };
        let tag_url = |item: &InlineItem| -> String {
            let parts = link_path_parts(&item.target);
            let mut start = item.from + 1;
            if text[start..].starts_with("[[") {
                start += 2;
            }
            let start = skip_spaces(start, item.to);
            for p in parts.iter().take(parts.len().saturating_sub(1)) {
                if position <= start + p.to {
                    return tag_href(&item.target[..p.to]);
                }
            }
            tag_href(&item.target)
        };
        let mut url = String::new();
        let formulas = find_math_spans(&masked);
        lex_inline_outside_math(
            text,
            &masked,
            &formulas,
            &mut |item: &InlineItem| {
                if position < item.from || position > item.to {
                    return;
                }
                let found = match item.kind {
                    InlineKind::Wiki | InlineKind::Embed => wiki_url(item),
                    InlineKind::Markdown | InlineKind::Image => {
                        if has_url_scheme(&item.dest.target) {
                            external_href(&item.dest.target)
                        } else {
                            page_href(&item.dest.target, &item.dest.heading, &item.dest.block_id)
                        }
                    }
                    InlineKind::BlockRef | InlineKind::BlockEmbed => {
                        format!("block:{}", item.target)
                    }
                    InlineKind::Url | InlineKind::Autolink => external_href(&item.target),
                    InlineKind::Tag => tag_url(item),
                };
                if !found.is_empty() {
                    url = found;
                }
            },
            None,
        );
        url
    }

    /// The renderer proper. `body` is the text the `<from>-<to>` hrefs count in (UTF-16 units),
    /// `runs` map `text` to it; `task_marker`: a leading task marker is recognised; `trace`: the
    /// source anchors of the top-level HTML (positions in the body).
    #[allow(clippy::too_many_arguments)]
    fn render_inline(
        &self,
        text: &str,
        body: &str,
        top_level: bool,
        depth: usize,
        runs: &SourceRuns,
        task_marker: bool,
        trace: Option<&mut Vec<HtmlSourceAnchor>>,
    ) -> String {
        if text.is_empty() {
            return String::new();
        }
        if depth > MAX_DEPTH {
            return escape_text(text);
        }
        let ctx = &self.ctx;
        let pal = &ctx.palette;
        let units = Utf16Cursor::new(body);
        // "<from>-<to>": the UTF-16 range in the body that a link names.
        let body_range = |from: usize, to: usize| {
            format!(
                "{}-{}",
                units.units(to_body(runs, from)),
                units.units(to_body(runs, to))
            )
        };
        let mut atoms: Vec<Atom> = Vec::new();

        // Encrypted text: a locked chip, never its ciphertext — at the top level an
        // `encrypted:<from>-<to>` link naming its range in the body.
        let english = ctx.locale == UiLocale::English;
        let encrypted_chip = |e: &EncryptedSpan| {
            let label = format!(
                "\u{1F512} {}",
                if e.hint.is_empty() {
                    if english { "Encrypted" } else { "Zaszyfrowane" }.to_string()
                } else {
                    elided(&e.hint, 40)
                }
            );
            if !top_level {
                return chip(&pal.neutral, &label);
            }
            link_chip(
                &format!("encrypted:{}", body_range(e.from, e.to)),
                &pal.neutral,
                &label,
            )
        };
        let may_encrypt = may_contain_encrypted(text);

        // Code spans and comments.
        let mut masked_bytes = text.as_bytes().to_vec();
        for span in inline_spans(text, MaskOptions::default()) {
            for m in &mut masked_bytes[span.from..span.to] {
                if !is_line_break(*m) {
                    *m = b' ';
                }
            }
            if span.kind != InlineSpanKind::Code {
                // A hidden encrypted fragment is a `%%…%%` comment: shown as its chip.
                let fragment = if may_encrypt && span.kind == InlineSpanKind::Comment {
                    encrypted_fragment_at(text, span.from, span.to)
                } else {
                    None
                };
                let html = fragment.map(|f| encrypted_chip(&f)).unwrap_or_default();
                atoms.push(Atom::new(span.from, span.to, html));
                continue;
            }
            let mut content = text[span.from + span.fence..span.to - span.fence]
                .replace("\r\n", " ")
                .replace(['\n', '\r'], " ");
            if content.len() >= 2
                && content.starts_with(' ')
                && content.ends_with(' ')
                && !content.trim().is_empty()
            {
                content = content[1..content.len() - 1].to_string();
            }
            let trimmed = content.trim();
            if (ctx.inline_calc.is_some() || ctx.inline_query.is_some())
                && let Some(expr) = trimmed.strip_prefix('=')
            {
                // The calculator first, then Dataview.
                let expr = expr.trim();
                let result = match &ctx.inline_calc {
                    Some(calc) if !expr.is_empty() => calc(expr),
                    _ => String::new(),
                };
                let query = match &ctx.inline_query {
                    Some(q)
                        if (result.is_empty() || result == INLINE_CALC_ERROR)
                            && !expr.is_empty() =>
                    {
                        q(expr)
                    }
                    _ => None,
                };
                if let Some(query) = &query
                    && !query.error.is_empty()
                {
                    let colors = ChipColors::new(
                        pal.overdue.foreground.clone(),
                        pal.neutral.background.clone(),
                    );
                    atoms.push(Atom::new(
                        span.from,
                        span.to,
                        chip(&colors, &format!("\u{26A0} {}", query.error)),
                    ));
                    continue;
                }
                if let Some(query) = &query
                    && !query.markdown.is_empty()
                {
                    // Plain text in a chip, as a result; links, tags and other Markdown rendered.
                    let mut inner = ctx.clone();
                    inner.inline_calc = None;
                    inner.inline_query = None;
                    inner.macro_view = None;
                    inner.date_links = false;
                    inner.day_links = false;
                    let html = InlineRenderer::new(inner).render_inline(
                        &query.markdown,
                        &query.markdown,
                        true,
                        depth + 1,
                        &[],
                        false,
                        None,
                    );
                    // Links naming a range of the text would name one of the value's: their
                    // chips stay, without the link.
                    let html = strip_range_links(&html);
                    let html = if html.contains('<') {
                        html
                    } else {
                        chip(&pal.neutral, &query.text)
                    };
                    atoms.push(Atom::new(span.from, span.to, html));
                    continue;
                }
                if !result.is_empty() {
                    atoms.push(Atom::new(span.from, span.to, chip(&pal.neutral, &result)));
                    continue;
                }
            }
            atoms.push(Atom::new(
                span.from,
                span.to,
                format!(
                    "<code style=\"background-color:{}\">{}</code>",
                    safe_color(&pal.code_background),
                    esc(&content)
                ),
            ));
        }

        // Visible encrypted fragments (`🔐γ … 🔐`) outside code and comments.
        if may_encrypt {
            let masked_now = String::from_utf8_lossy(&masked_bytes).into_owned();
            if may_contain_encrypted(&masked_now) {
                for e in find_encrypted_fragments(&masked_now) {
                    atoms.push(Atom::new(e.from, e.to, encrypted_chip(&e)));
                    masked_bytes[e.from..e.to].fill(b' ');
                }
            }
        }
        // (Whole characters were blanked: still UTF-8.)
        let masked = String::from_utf8(masked_bytes)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());

        // Coloured highlights: `<mark …>` … `</mark>` pairs, the palette's colours.
        for (pair, p) in find_mark_pairs(&masked).into_iter().enumerate() {
            let tint = if p.open.color == HighlightColor::Default {
                pal.highlight_background.as_str()
            } else {
                highlight_tint(p.open.color)
            };
            atoms.push(Atom {
                pair: Some(pair),
                ..Atom::new(
                    p.open.from,
                    p.open.to,
                    format!("<span style=\"background-color:{}\">", safe_color(tint)),
                )
            });
            atoms.push(Atom {
                pair: Some(pair),
                ..Atom::new(p.close.from, p.close.to, "</span>".into())
            });
        }

        // Clozes: the answer tinted as a highlight, the braces, number and hint hidden.
        if masked.contains("{{") {
            // (Numbers apart from the <mark> pairs'.)
            for (pair, c) in (1usize << 20..).zip(find_clozes(&masked)) {
                atoms.push(Atom {
                    pair: Some(pair),
                    ..Atom::new(
                        c.from,
                        c.text_from,
                        format!(
                            "<span style=\"background-color:{}\">",
                            safe_color(&pal.highlight_background)
                        ),
                    )
                });
                atoms.push(Atom {
                    pair: Some(pair),
                    ..Atom::new(c.text_to, c.to, "</span>".into())
                });
            }
        }

        // Formulas: $…$ and $$…$$, found in the masked text.
        for span in find_math_spans(&masked) {
            atoms.push(Atom::new(
                span.from,
                span.to,
                render_math(&text[span.content_from..span.content_to], span.display),
            ));
        }

        // Macros of extensions, found in the masked text.
        if let Some(macro_view) = &ctx.macro_view {
            for span in find_macros(&masked) {
                let href = if top_level {
                    format!("macro:{}", body_range(span.from, span.to))
                } else {
                    String::new()
                };
                let html = macro_html(
                    &macro_view(&span),
                    &span,
                    pal,
                    ctx.locale,
                    &href,
                    &ctx.resolve_page,
                );
                atoms.push(Atom::new(span.from, span.to, html));
            }
        }

        if top_level {
            self.top_level_atoms(text, &masked, depth, task_marker, &body_range, &mut atoms);
        }

        // Backslash escapes; a backslash at the end of a line is a hard line break (hidden).
        let mb = masked.as_bytes();
        let mut i = 0;
        while i + 1 < mb.len() {
            if mb[i] == b'\\' && is_ascii_punct(mb[i + 1]) {
                atoms.push(Atom::new(i, i + 2, esc(&text[i + 1..i + 2])));
                i += 1;
            } else if mb[i] == b'\\' && is_line_break(mb[i + 1]) {
                atoms.push(Atom::new(i, i + 1, String::new()));
            }
            i += 1;
        }

        // The earliest (then longest) atom wins; atoms overlapping a kept one are dropped.
        atoms.sort_by(|a, b| a.from.cmp(&b.from).then(b.to.cmp(&a.to)));
        let mut kept: Vec<Atom> = Vec::with_capacity(atoms.len());
        let mut end = 0;
        for a in atoms {
            if a.from >= end && a.to > a.from {
                end = a.to;
                kept.push(a);
            }
        }
        // A mark tag whose partner went with another construct is text.
        let mut mark_tags: HashMap<usize, usize> = HashMap::new();
        for a in &kept {
            if let Some(p) = a.pair {
                *mark_tags.entry(p).or_default() += 1;
            }
        }
        for a in &mut kept {
            if a.footnote {
                a.html = format!("<sup>{}</sup>", esc(&text[a.from + 2..a.to - 1]));
            } else if let Some(p) = a.pair
                && mark_tags.get(&p) != Some(&2)
            {
                a.html = escape_text(&text[a.from..a.to]);
            }
        }
        let mut pieces = build_pieces(text, kept);
        process_emphasis(&mut pieces, pal);
        assemble(text, &pieces, if depth == 0 { trace } else { None }, runs)
    }

    /// Line-level syntax, the task marker, links and the rest of the lexer's constructs, tokens
    /// and footnotes: the atoms only the top level has.
    fn top_level_atoms(
        &self,
        text: &str,
        masked: &str,
        depth: usize,
        task_marker: bool,
        body_range: &dyn Fn(usize, usize) -> String,
        atoms: &mut Vec<Atom>,
    ) {
        let ctx = &self.ctx;
        let pal = &ctx.palette;
        // Line-level syntax: hidden lines (`id::`, `collapsed::`, drawers), property keys, ids.
        let mut in_drawer = false;
        for (k, line) in split_lines(masked).iter().enumerate() {
            let indent = indent_of(line.text).chars;
            let content = &line.text[indent..];
            let mut hidden = false;
            if in_drawer {
                hidden = true;
                in_drawer = !is_drawer_end(content);
            } else if k > 0 && is_drawer_start(content) && !is_drawer_end(content) {
                hidden = true;
                in_drawer = true;
            } else if let Some(pm) = match_property_line(content) {
                let key = to_lower(&pm.key);
                if key == "id" || key == "collapsed" {
                    hidden = true;
                } else {
                    let space = if pm.value_from == pm.value_to {
                        ""
                    } else {
                        " "
                    };
                    atoms.push(Atom::new(
                        line.start + indent,
                        line.start + indent + pm.value_from,
                        muted(pal, &format!("{}:", esc(&pm.key))) + space,
                    ));
                }
            }
            if hidden {
                atoms.push(Atom::new(
                    line.start,
                    line.start + line.text.len() + line.eol.as_str().len(),
                    String::new(),
                ));
                continue;
            }
            if let Some(id) = block_id_at_end(line.text) {
                atoms.push(Atom::new(
                    line.start + id.from,
                    line.start + id.to,
                    String::new(),
                ));
            }
        }

        // Leading task marker.
        let mut task_status = None;
        if task_marker && let Some(marker) = match_task_marker_masked(text, masked, 0) {
            task_status = Some(marker.status);
            let mut html = String::new();
            if ctx.task_checkbox {
                let closed = matches!(marker.status, TaskStatus::Done | TaskStatus::Cancelled);
                html = link(
                    "task:toggle",
                    if closed {
                        &pal.done.foreground
                    } else {
                        &pal.link
                    },
                    task_glyph(marker.status),
                ) + "&nbsp;";
            }
            atoms.push(Atom::new(marker.from, marker.content_start, html));
        }

        // A page link's target exists (unset or no target: it does).
        let resolves = |target: &str| {
            target.is_empty()
                || ctx
                    .resolve_page
                    .as_ref()
                    .is_none_or(|r| r(target).is_some())
        };
        // Links, embeds, block references, URLs, tags.
        lex_inline(text, masked, &mut |item: &InlineItem| {
            let source = &text[item.from..item.to];
            let mut html = String::new();
            let mut inner = None;
            match item.kind {
                InlineKind::Wiki => html = self.wiki_html(item, body_range, &resolves),
                InlineKind::Embed => {
                    let w = &item.wiki;
                    let ext = match w.target.rfind('.') {
                        Some(dot) => to_lower(&w.target[dot..]),
                        None => String::new(),
                    };
                    let attachment = !ext.is_empty() && ext != ".md" && !ext.contains('/');
                    let hidden = !attachment
                        && ctx.hide_transclusions
                        && (!w.target.is_empty()
                            || !w.heading.is_empty()
                            || !w.block_id.is_empty());
                    if !hidden {
                        let mut name = if attachment {
                            w.target.clone()
                        } else {
                            shown_target(ctx, &w.target)
                        };
                        if !w.heading.is_empty() {
                            name = format!("{name} › {}", w.heading);
                        } else if !w.block_id.is_empty() {
                            name = format!("{name} › ^{}", w.block_id);
                        }
                        let icon = if attachment { "📎 " } else { "⧉ " };
                        html = link(
                            &page_href(&w.target, &w.heading, &w.block_id),
                            if resolves(&w.target) {
                                &pal.link
                            } else {
                                &pal.unresolved
                            },
                            &esc(&format!("{icon}{name}")),
                        );
                    }
                }
                InlineKind::Markdown | InlineKind::Image => {
                    let dest = &item.dest;
                    let label_text = &text[item.md.text_from..item.md.text_to];
                    let mut label = self.render_inline(
                        label_text,
                        label_text,
                        false,
                        depth + 1,
                        &[],
                        true,
                        None,
                    );
                    if label.is_empty() {
                        label = esc(&dest.target);
                    }
                    if item.kind == InlineKind::Image {
                        label = format!("🖼&nbsp;{label}");
                    }
                    if has_url_scheme(&dest.target) {
                        let href = external_href(&dest.target);
                        if href.is_empty() {
                            html = escape_text(source);
                        } else {
                            html = link(&href, &pal.link, &label);
                            inner = plain_label(&html, &label, label_text, item);
                        }
                    } else {
                        let resolved = resolves(&dest.target);
                        let href = page_href(&dest.target, &dest.heading, &dest.block_id);
                        if resolved
                            && item.kind == InlineKind::Markdown
                            && !dest.target.is_empty()
                            && let Some(icon) = &ctx.page_icon
                        {
                            html = icon_link(&href, &pal.link, &icon(&dest.target));
                        }
                        html.push_str(&link(
                            &href,
                            if resolved { &pal.link } else { &pal.unresolved },
                            &label,
                        ));
                        inner = plain_label(&html, &label, label_text, item);
                    }
                }
                InlineKind::BlockRef | InlineKind::BlockEmbed => {
                    let hidden = item.kind == InlineKind::BlockEmbed && ctx.hide_transclusions;
                    if !hidden {
                        // The block as the text it shows (a link by its label, no emphasis).
                        let block_text = ctx
                            .block_text
                            .as_ref()
                            .and_then(|b| b(&item.target))
                            .map(|t| strip_inline_markup(&t));
                        let prefix = if item.kind == InlineKind::BlockEmbed {
                            "⧉ "
                        } else {
                            ""
                        };
                        let shown = match &block_text {
                            Some(t) => format!("{prefix}{t}"),
                            None => format!("{prefix}(({}))", item.target),
                        };
                        html = link(
                            &format!("block:{}", item.target),
                            if block_text.is_some() {
                                &pal.link
                            } else {
                                &pal.unresolved
                            },
                            &esc(&shown),
                        );
                    }
                }
                InlineKind::Url | InlineKind::Autolink => {
                    let href = external_href(&item.target);
                    let shown = if item.kind == InlineKind::Url {
                        item.target.as_str()
                    } else {
                        &source[1..source.len() - 1]
                    };
                    html = if href.is_empty() {
                        escape_text(source)
                    } else {
                        link(&href, &pal.link, &esc(shown))
                    };
                }
                InlineKind::Tag => html = tag_html(&item.target, pal),
            }
            atoms.push(Atom {
                inner,
                ..Atom::new(item.from, item.to, html)
            });
        });

        // Metadata tokens as chips.
        let human = |t: &Token| {
            t.spec()
                .map(|s| format_human(&s, ctx.locale, ctx.today))
                .unwrap_or_default()
        };
        let open = task_status.is_some_and(is_open_status);
        let overdue = |date: Option<Date>| {
            open && ctx
                .today
                .is_some_and(|today| date.is_none_or(|d| d < today))
        };
        // With `date_links` a chip is a <scheme><from>-<to> link: its menu changes the token.
        let menu_chip = |scheme: &str, from: usize, to: usize, c: &ChipColors, label: &str| {
            if ctx.date_links {
                link_chip(&format!("{scheme}{}", body_range(from, to)), c, label)
            } else {
                chip(c, label)
            }
        };
        let date_chip = |tok: &Token, c: &ChipColors, emoji: &str| {
            menu_chip(
                "date:",
                tok.from,
                tok.to,
                c,
                &format!("{emoji} {}", human(tok)),
            )
        };
        for tok in find_tokens(masked) {
            let source = &text[tok.from..tok.to];
            let mut to = tok.to;
            let html = match tok.kind {
                TokenKind::Due => date_chip(
                    &tok,
                    if overdue(tok.date) {
                        &pal.overdue
                    } else {
                        &pal.due
                    },
                    "📅",
                ),
                TokenKind::Scheduled => date_chip(&tok, &pal.scheduled, "⏳"),
                TokenKind::Start => date_chip(&tok, &pal.neutral, "🛫"),
                TokenKind::Created => date_chip(&tok, &pal.neutral, "➕"),
                TokenKind::Done => date_chip(&tok, &pal.done, "✅"),
                TokenKind::Cancelled => date_chip(&tok, &pal.done, "❌"),
                TokenKind::Recurrence => {
                    // Only a rule that parses is a chip; anything else stays text.
                    let Some((rule, rule_end)) = recurrence_prefix(masked, &tok) else {
                        continue;
                    };
                    to = rule_end;
                    menu_chip(
                        "recur:",
                        tok.from,
                        rule_end,
                        &pal.recurrence,
                        &format!("🔁 {}", format_recurrence(&rule, ctx.locale)),
                    )
                }
                TokenKind::Reminder | TokenKind::ReminderCompat => link_chip(
                    &format!("reminder:{}", body_range(tok.from, tok.to)),
                    if tok.alarm { &pal.alarm } else { &pal.reminder },
                    &reminder_chip_label(tok.spec().as_ref(), tok.alarm, ctx.locale, ctx.today),
                ),
                TokenKind::Priority => {
                    if ctx.date_links {
                        format!(
                            "<a href=\"prio:{}\" style=\"color:{};text-decoration:none\">{}</a>",
                            body_range(tok.from, tok.to),
                            safe_color(&pal.muted),
                            esc(source)
                        )
                    } else {
                        esc(source)
                    }
                }
                TokenKind::LogseqPriority => {
                    menu_chip("prio:", tok.from, tok.to, &pal.neutral, &source[2..3])
                }
                TokenKind::DependsOn => match &ctx.task_dependency {
                    Some(dependency) => dependency_chips(&tok.value, dependency, pal),
                    None => muted(pal, &esc(source)),
                },
                TokenKind::TaskId | TokenKind::OnCompletion => muted(pal, &esc(source)),
                TokenKind::Planning => {
                    let mut html = if tok.field == TokenKind::Due {
                        chip(
                            if overdue(tok.date) {
                                &pal.overdue
                            } else {
                                &pal.due
                            },
                            &format!("📅 {}", human(&tok)),
                        )
                    } else {
                        chip(&pal.scheduled, &format!("⏳ {}", human(&tok)))
                    };
                    if let Some(rule) = repeater_to_rule(&tok.repeater) {
                        html.push(' ');
                        html.push_str(&chip(
                            &pal.recurrence,
                            &format!("🔁 {}", format_recurrence(&rule, ctx.locale)),
                        ));
                    }
                    html
                }
            };
            atoms.push(Atom::new(tok.from, to, html));
        }

        // Footnote references [^1]. The end found for one "[^" is the end of every later one
        // before it, and only kept references get their html: hostile "[^[^[^…" stays linear.
        let mb = masked.as_bytes();
        let mut stop = 0;
        let mut search = 0;
        while let Some(found) = masked[search..].find("[^") {
            let i = search + found;
            search = i + 2;
            if stop < i + 2 {
                stop = i + 2;
                while stop < mb.len()
                    && mb[stop] != b']'
                    && !char_at(masked, stop).is_some_and(char::is_whitespace)
                {
                    stop += char_at(masked, stop).map_or(1, char::len_utf8);
                }
            }
            if stop > i + 2 && mb.get(stop) == Some(&b']') && mb.get(stop + 1) != Some(&b':') {
                atoms.push(Atom {
                    footnote: true,
                    ..Atom::new(i, stop + 1, String::new())
                });
            }
        }
    }

    /// A wiki link: its label (alias, target, linked block's text), a `day:` link, the path
    /// parts, the page's icon.
    fn wiki_html(
        &self,
        item: &InlineItem,
        body_range: &dyn Fn(usize, usize) -> String,
        resolves: &dyn Fn(&str) -> bool,
    ) -> String {
        let ctx = &self.ctx;
        let pal = &ctx.palette;
        let w = &item.wiki;
        let mut label = w.display.clone();
        let mut frag_label = String::new();
        let mut page = String::new();
        if label.is_empty() {
            frag_label = if !w.heading.is_empty() {
                w.heading.clone()
            } else if !w.block_id.is_empty() {
                format!("^{}", w.block_id)
            } else {
                String::new()
            };
            // [[Page#^id]] reads like ((id)): "Page › the block's text…".
            if w.heading.is_empty()
                && !w.block_id.is_empty()
                && let Some(linked) = &ctx.linked_block_text
                && let Some(block_text) = linked(&w.target, &w.block_id)
            {
                let shown = simplified(&strip_inline_markup(&block_text));
                if !shown.is_empty() {
                    frag_label = elided(&shown, MAX_BLOCK_LINK_TEXT);
                }
            }
            page = shown_target(ctx, &w.target);
            label = if page.is_empty() {
                frag_label.clone()
            } else if frag_label.is_empty() {
                page.clone()
            } else {
                format!("{page} › {frag_label}")
            };
        }
        let resolved = resolves(&w.target);
        let color = if resolved { &pal.link } else { &pal.unresolved };
        let day = is_day_link(ctx, w);
        let href = if day {
            format!("day:{}", body_range(item.from, item.to))
        } else {
            page_href(&w.target, &w.heading, &w.block_id)
        };
        // A page in a folder: every path part a link of its own.
        let parts = if ctx.resolve_link_part.is_some()
            && !day
            && w.display.is_empty()
            && !w.target.is_empty()
            && page == w.target
        {
            link_path_parts(&w.target)
        } else {
            Vec::new()
        };
        let mut html = String::new();
        if resolved
            && !day
            && !w.target.is_empty()
            && let Some(icon) = &ctx.page_icon
        {
            html = icon_link(&href, &pal.link, &icon(&w.target));
        }
        if parts.len() < 2 {
            html.push_str(&link(&href, color, &esc(&label)));
            return html;
        }
        let target = w.target.as_str();
        for k in 0..parts.len() - 1 {
            let kind = ctx
                .resolve_link_part
                .as_ref()
                .map_or(LinkPartTargetKind::New, |r| r(target, k + 1));
            html.push_str(&link(
                &link_part_url(target, k + 1),
                if kind == LinkPartTargetKind::New {
                    &pal.unresolved
                } else {
                    &pal.link
                },
                &esc(&target[parts[k].from..parts[k].to]),
            ));
            html.push_str(&muted(pal, &esc(&target[parts[k].to..parts[k + 1].from])));
        }
        let last = parts[parts.len() - 1];
        let mut last_label = target[last.from..last.to].to_string();
        if !frag_label.is_empty() {
            last_label = format!("{last_label} › {frag_label}");
        }
        html.push_str(&link(&href, color, &esc(&last_label)));
        html
    }

    fn render_block_impl(
        &self,
        body: &str,
        kind: BlockKind,
        trace: Option<&mut Vec<HtmlSourceAnchor>>,
    ) -> String {
        let lines = split_lines(body);
        let first_line = lines.first().map_or("", |l| l.text);
        // The lines from `from` on without their quote prefixes (bullets shown as "•"), plus
        // the runs mapping the result back to the body.
        let strip_quotes = |from: usize, runs: &mut Vec<(usize, usize)>| {
            // Lines of a display formula between `$$` lines keep their "- " / "+ ".
            let unquoted = |k: usize| {
                let t = lines[k].text;
                t[quote_prefix_of(t).length..].trim()
            };
            let mut formula = vec![false; lines.len()];
            let mut k = from;
            while k < lines.len() {
                if unquoted(k) != "$$" {
                    k += 1;
                    continue;
                }
                let mut j = k + 1;
                while j < lines.len() && !unquoted(j).is_empty() && unquoted(j) != "$$" {
                    j += 1;
                }
                if j == lines.len() || unquoted(j) != "$$" {
                    k += 1;
                    continue; // no closing line before a blank one: text
                }
                for f in &mut formula[k + 1..j] {
                    *f = true;
                }
                k = j + 1;
            }
            let mut out = String::new();
            for k in from..lines.len() {
                if k > from {
                    out.push('\n');
                }
                let t = lines[k].text;
                let q = quote_prefix_of(t).length;
                let t = &t[q..];
                let line_start = lines[k].start + q;
                runs.push((out.len(), line_start));
                let marker = if formula[k] {
                    None
                } else {
                    match_list_marker(t)
                };
                match marker {
                    Some(lm) if !lm.ordered => {
                        out.push_str(&t[..lm.indent.chars]);
                        // "•" stands for the marker and " " for the blank after it (one UTF-16
                        // unit each in the C++, three bytes and one here): runs of their own. A
                        // marker ending the line: "• " stands for it alone.
                        runs.push((out.len(), line_start + lm.indent.chars));
                        out.push('•');
                        if lm.indent.chars + 1 < t.len() {
                            runs.push((out.len(), line_start + lm.indent.chars + 1));
                        }
                        out.push(' ');
                        runs.push((out.len(), line_start + lm.content_start));
                        out.push_str(&t[lm.content_start..]);
                    }
                    _ => out.push_str(t),
                }
            }
            out
        };
        match kind {
            BlockKind::ListItem => {
                return self.render_inline(body, body, true, 0, &[], true, trace);
            }
            BlockKind::Paragraph => {
                return self.render_inline(body, body, true, 0, &[], false, trace);
            }
            BlockKind::Heading => {
                if let Some(atx) = match_atx_heading(first_line) {
                    let mut title = &first_line[atx.prefix_length..];
                    // Closing sequence: `(?:^|[ \t]+)#+[ \t]*$`
                    let e = trim_end_blanks(title).len();
                    let tb = title.as_bytes();
                    let mut k = e;
                    while k > 0 && tb[k - 1] == b'#' {
                        k -= 1;
                    }
                    if k < e && (k == 0 || is_space_or_tab(tb[k - 1])) {
                        title = trim_end_blanks(&title[..k]);
                    }
                    return self.render_inline(
                        title,
                        body,
                        true,
                        0,
                        &[(0, atx.prefix_length)],
                        false,
                        trace,
                    );
                }
                // Setext: the lines above the underline (line breaks normalised to "\n").
                let mut text = String::new();
                let mut runs = Vec::new();
                for (k, line) in lines.iter().enumerate().take(lines.len().saturating_sub(1)) {
                    if k > 0 {
                        text.push('\n');
                    }
                    runs.push((text.len(), line.start));
                    text.push_str(line.text);
                }
                let text = if runs.is_empty() { body } else { &text };
                return self.render_inline(text, body, true, 0, &runs, false, trace);
            }
            BlockKind::Quote => {
                let mut runs = Vec::new();
                let text = strip_quotes(0, &mut runs);
                return self.render_inline(&text, body, true, 0, &runs, false, trace);
            }
            BlockKind::Callout => {
                let q = quote_prefix_of(first_line).length;
                let first = &first_line[q..];
                let mut title_start = q;
                // The type as written, when the title is made of it (no title written).
                let mut type_written = None;
                let title = match match_callout_header(first) {
                    Some(header) => {
                        let mut title = first[header.title_start..].to_string();
                        title_start += header.title_start;
                        if title.trim().is_empty() && !header.kind.is_empty() {
                            title = upper_first(&header.kind);
                            let length = first[2..].find(']').unwrap_or(0);
                            type_written = Some((q + 2, q + 2 + length));
                        }
                        title
                    }
                    None => first.to_string(),
                };
                let mut runs = Vec::new();
                let rest = strip_quotes(1, &mut runs);
                let mut rest_anchors = Vec::new();
                let mut title_anchors = Vec::new();
                let tracing = trace.is_some();
                let rest_html = self.render_inline(
                    &rest,
                    body,
                    true,
                    0,
                    &runs,
                    false,
                    tracing.then_some(&mut rest_anchors),
                );
                let title_html = self.render_inline(
                    &title,
                    body,
                    true,
                    0,
                    &[(0, title_start)],
                    false,
                    tracing.then_some(&mut title_anchors),
                );
                let mut out = format!("<b>{title_html}</b>");
                let rest_at = out.len() + 5;
                if !rest_html.is_empty() {
                    out.push_str("<br/>");
                    out.push_str(&rest_html);
                }
                if let Some(trace) = trace {
                    if let Some((from, to)) = type_written {
                        // A title made of the type is not in the text: it shows the type as a
                        // whole (the C++ maps it onto the text after the header).
                        if !title_html.is_empty() {
                            trace.push(HtmlSourceAnchor {
                                html_from: 3,
                                html_to: 3 + title_html.len(),
                                source_from: from,
                                source_to: to,
                            });
                        }
                    } else {
                        for a in &title_anchors {
                            trace.push(HtmlSourceAnchor {
                                html_from: a.html_from + 3,
                                html_to: a.html_to + 3,
                                ..*a
                            });
                        }
                    }
                    if !rest_html.is_empty() {
                        for a in &rest_anchors {
                            trace.push(HtmlSourceAnchor {
                                html_from: a.html_from + rest_at,
                                html_to: a.html_to + rest_at,
                                ..*a
                            });
                        }
                    }
                }
                return out;
            }
            BlockKind::Rule => return "<hr/>".into(),
            BlockKind::Html => {
                // Nothing but HTML comments (an Obsidian Spaced Repetition plugin's scheduling
                // comment) is hidden as a comment inside a line is.
                if only_html_comments(body) {
                    return String::new();
                }
            }
            BlockKind::Code | BlockKind::Table | BlockKind::Frontmatter => {
                let html = esc(body);
                if let Some(trace) = trace
                    && !html.is_empty()
                {
                    trace.push(HtmlSourceAnchor {
                        html_from: 5,
                        html_to: 5 + html.len(),
                        source_from: 0,
                        source_to: body.len(),
                    });
                }
                return format!("<pre>{html}</pre>");
            }
        }
        if let Some(trace) = trace {
            trace_text(body, 0, body.len(), 0, trace, &[], None);
        }
        escape_text(body)
    }
}

/// A callout's type as its title: the first character upper-cased (one UTF-16 unit in the C++:
/// an astral one stays).
fn upper_first(kind: &str) -> String {
    let mut chars = kind.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let head = if bmp(first).is_some() {
        to_upper(first.encode_utf8(&mut [0; 4]))
    } else {
        first.to_string()
    };
    head + chars.as_str()
}

/// One chip per id of a `⛔ a,b` token: the task it waits for, a `taskdep:` link to it.
fn dependency_chips(
    ids: &str,
    dependency: &Callback<'_, Option<TaskDependencyView>>,
    pal: &Palette,
) -> String {
    let mut chips = Vec::new();
    for part in ids.split(',') {
        let id = part.trim();
        if id.is_empty() {
            continue;
        }
        let href = format!("taskdep:{id}");
        let Some(dep) = dependency(id) else {
            let colors = ChipColors::new(pal.unresolved.clone(), pal.neutral.background.clone());
            chips.push(link_chip(&href, &colors, &format!("⛔ {id}?")));
            continue;
        };
        let label = simplified(&dep.text);
        let shown = if label.is_empty() {
            id.to_string()
        } else {
            elided(&label, MAX_DEPENDENCY_TEXT)
        };
        chips.push(link_chip(
            &href,
            if dep.open { &pal.overdue } else { &pal.done },
            &format!("⛔ {shown}"),
        ));
    }
    chips.join(" ")
}

/// A tag chip; a nested tag (`#praca/raporty`) one chip of a `tag:` link per path part.
fn tag_html(target: &str, pal: &Palette) -> String {
    let parts = link_path_parts(target);
    if parts.len() >= 2 {
        let tint = format!(
            "style=\"color:{};text-decoration:none;background-color:{}\">",
            safe_color(&pal.tag.foreground),
            safe_color(&pal.tag.background)
        );
        let mut html = String::new();
        for (k, p) in parts.iter().enumerate() {
            let last = k + 1 == parts.len();
            html.push_str(&format!(
                "<a href=\"{}\" {tint}{}{}{}</a>",
                tag_href(&target[..p.to]),
                if k == 0 { "&nbsp;#" } else { "" },
                esc(&target[p.from..p.to]),
                if last { "&nbsp;" } else { "" }
            ));
            if !last {
                html.push_str(&format!(
                    "<span {tint}{}</span>",
                    esc(&target[p.to..parts[k + 1].from])
                ));
            }
        }
        return html;
    }
    format!(
        "<a href=\"{}\" style=\"color:{};background-color:{};text-decoration:none\">&nbsp;#{}&nbsp;</a>",
        tag_href(target),
        safe_color(&pal.tag.foreground),
        safe_color(&pal.tag.background),
        esc(target)
    )
}

/// `body` holds HTML comments and white space only (and at least one comment).
fn only_html_comments(body: &str) -> bool {
    let mut i = 0;
    let mut any = false;
    while let Some(c) = char_at(body, i) {
        if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        }
        if !body[i..].starts_with("<!--") {
            return false;
        }
        let Some(close) = body[i + 4..].find("-->") else {
            return false;
        };
        i = i + 4 + close + 3;
        any = true;
    }
    any
}
