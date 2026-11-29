//! The page view: one row per block in a `list` (heights measured as rows come into view, as
//! Atrament's measured list does), rows as `StyledText` with runs; the edited block is a
//! `TextInput`. Metrics and colours are Atrament's PageView's (tests/bench/bench_atrament_window).

use std::{borrow::Cow, rc::Rc};

use gpui::{
    AnyElement, App, Context, Entity, Focusable, FontStyle, FontWeight, IntoElement, ListAlignment, ListState, Render, Role,
    SharedString, StrikethroughStyle, StyledText, TextRun, Window, div, font, list, prelude::*, px, rgb,
};

use crate::input::TextInput;
use crate::page::{Block, Kind, Look};

pub const BODY: &str = "Brulion Inter";
pub const MONO: &str = "Brulion JetBrains Mono";

// PageView's metrics (pageview.h PageMetrics, the bench's contentX / contentWidth).
const CONTENT_X: f32 = 240.;
const CONTENT_WIDTH: f32 = 760.;
const GUTTER: f32 = 36.; // the fold arrow's column (16) + the bullet's (20)
const INDENT: f32 = 24.;
const ROW_PAD: f32 = 3.;
const FONT: f32 = 16.;
const LINE: f32 = 24.;
const HEADING: [f32; 7] = [16., 28., 23., 20., 18., 16., 15.];

const TEXT: u32 = 0x1f2328;
const MUTED: u32 = 0x6e7781;
const LINK: u32 = 0x7a5ea3;
const TAG: u32 = 0x2b5f8f;
const TAG_BG: u32 = 0xf0f5fb;
const HIGHLIGHT_BG: u32 = 0xfae2b5;
const CODE_BG: u32 = 0xf3eee2;

/// Brulion's bundled fonts, the ones Atrament lays the page out in (`sample`: also the weights
/// and Literata of the typography sample). In the browser they are compiled in.
#[cfg(not(target_family = "wasm"))]
pub fn load_fonts(cx: &App, sample: bool) {
    let dir = std::env::var("BRULION_FONTS")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/fonts").to_string());
    let files = [
        "ui/BrulionInter-Regular.ttf",
        "ui/BrulionInter-Bold.ttf",
        "ui/BrulionInter-Italic.ttf",
        "ui/BrulionJetBrainsMono-Regular.ttf",
        "BrulionEmoji.ttf",
    ];
    let extra = ["ui/BrulionInter-Medium.ttf", "ui/BrulionInter-SemiBold.ttf", "ui/BrulionLiterata-Regular.ttf"];
    let fonts: Vec<Cow<'static, [u8]>> = files
        .iter()
        .chain(if sample { &extra[..] } else { &[] })
        .map(|f| Cow::Owned(std::fs::read(format!("{dir}/{f}")).unwrap_or_else(|e| panic!("{dir}/{f}: {e}"))))
        .collect();
    cx.text_system().add_fonts(fonts).expect("Brulion's fonts");
}

#[cfg(target_family = "wasm")]
pub fn load_fonts(cx: &App, _sample: bool) {
    macro_rules! font {
        ($f:literal) => {
            Cow::Borrowed(&include_bytes!(concat!("../../../assets/fonts/", $f))[..])
        };
    }
    let fonts = vec![
        font!("ui/BrulionInter-Regular.ttf"),
        font!("ui/BrulionInter-Bold.ttf"),
        font!("ui/BrulionInter-Italic.ttf"),
        font!("ui/BrulionJetBrainsMono-Regular.ttf"),
        font!("BrulionEmoji.ttf"),
    ];
    cx.text_system().add_fonts(fonts).expect("Brulion's fonts");
}

pub struct PageView {
    /// BRULION_A11Y=1: each row an AccessKit node (an id, ListItem, its text as the label) —
    /// GPUI exposes only elements given an id and a role.
    a11y: bool,
    blocks: Rc<Vec<Block>>,
    pub list: ListState,
    editing: Option<(usize, Entity<TextInput>)>,
}

impl PageView {
    pub fn new(blocks: Vec<Block>, _cx: &mut Context<Self>) -> Self {
        let list = ListState::new(blocks.len(), ListAlignment::Top, px(200.));
        let a11y = std::env::var_os("BRULION_A11Y").is_some();
        Self { a11y, blocks: Rc::new(blocks), list, editing: None }
    }

    pub fn start_editing(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let source = self.blocks[row].source.clone();
        let input = cx.new(|cx| TextInput::new(cx, source));
        window.focus(&input.read(cx).focus_handle(cx), cx);
        self.editing = Some((row, input));
        self.list.splice(row..row + 1, 1);
        cx.notify();
    }

    pub fn edited(&self) -> Option<&Entity<TextInput>> {
        self.editing.as_ref().map(|(_, e)| e)
    }

    fn row(&self, ix: usize) -> AnyElement {
        let block = &self.blocks[ix];
        let (size, line, weight) = match block.kind {
            Kind::Heading(level) => (HEADING[level.min(6) as usize], 30., FontWeight::BOLD),
            _ => (FONT, LINE, FontWeight::NORMAL),
        };
        let left = CONTENT_X + GUTTER + INDENT * block.depth as f32;
        let content: AnyElement = match &self.editing {
            Some((row, input)) if *row == ix => input.clone().into_any_element(),
            _ => StyledText::new(SharedString::from(block.text.clone()))
                .with_runs(runs(block, weight))
                .into_any_element(),
        };
        let row = div()
            .w_full()
            .pl(px(left))
            .pr(px(1280. - CONTENT_X - CONTENT_WIDTH))
            .py(px(ROW_PAD))
            .relative()
            .text_size(px(size))
            .line_height(px(line))
            .child(marker(block, left))
            .child(content);
        if self.a11y {
            let role = if matches!(block.kind, Kind::Heading(_)) { Role::Heading } else { Role::ListItem };
            return row.id(("block", ix)).role(role).aria_label(block.text.clone()).into_any_element();
        }
        row.into_any_element()
    }
}

/// The bullet, or a task's box, in the gutter left of the text.
fn marker(block: &Block, left: f32) -> AnyElement {
    let top = ROW_PAD + LINE / 2.;
    match block.kind {
        Kind::Heading(_) => div().into_any_element(),
        Kind::Item => div()
            .absolute()
            .left(px(left - 13.))
            .top(px(top - 3.))
            .size(px(6.))
            .rounded_full()
            .bg(rgb(MUTED))
            .into_any_element(),
        Kind::Task { done } => {
            let b = div().absolute().left(px(left - 17.)).top(px(top - 7.)).size(px(14.)).rounded(px(2.));
            if done { b.bg(rgb(MUTED)) } else { b.border_1().border_color(rgb(MUTED)) }.into_any_element()
        }
    }
}

fn runs(block: &Block, weight: FontWeight) -> Vec<TextRun> {
    let done = block.kind == Kind::Task { done: true };
    let base = TextRun {
        len: 0,
        font: gpui::Font { weight, ..font(BODY) },
        color: if done { rgb(MUTED).into() } else { rgb(TEXT).into() },
        background_color: None,
        underline: None,
        strikethrough: done.then(|| StrikethroughStyle { thickness: px(1.), color: Some(rgb(MUTED).into()) }),
    };
    let mut out = Vec::with_capacity(block.spans.len() * 2 + 1);
    let mut at = 0;
    for span in &block.spans {
        if span.range.start > at {
            out.push(TextRun { len: span.range.start - at, ..base.clone() });
        }
        let mut r = TextRun { len: span.range.len(), ..base.clone() };
        match span.look {
            Look::Bold => r.font.weight = FontWeight::BOLD,
            Look::Italic => r.font.style = FontStyle::Italic,
            Look::Strike => {
                r.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: Some(r.color) })
            }
            Look::Highlight => r.background_color = Some(rgb(HIGHLIGHT_BG).into()),
            Look::Code => {
                r.font = font(MONO);
                r.background_color = Some(rgb(CODE_BG).into());
            }
            Look::Link => {
                if !done {
                    r.color = rgb(LINK).into()
                }
            }
            Look::Tag => {
                r.color = rgb(TAG).into();
                r.background_color = Some(rgb(TAG_BG).into());
            }
        }
        out.push(r);
        at = span.range.end;
    }
    if block.text.len() > at {
        out.push(TextRun { len: block.text.len() - at, ..base });
    }
    out
}

impl Render for PageView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(0xffffff))
            .font_family(BODY)
            .text_color(rgb(TEXT))
            .child(list(self.list.clone(), cx.processor(|this, ix, _window, _cx| this.row(ix))).size_full())
    }
}
