//! What the ports of `tests/atrament/layout/tst_atrament_layout.cpp` share: the fake paragraph
//! (words of given widths, a 10 px space, 20 px lines — the browser harness's inline-blocks), the
//! scene notation of `browser_scenes.html` and its parser, and the browser's rows read from the
//! C++ test itself (one source of truth for Chromium's results).

#![allow(dead_code)]

use std::cell::RefCell;
use std::rc::Rc;

use atrament_base::{Edges, Size, size};
use atrament_layout::*;

/// A style in one expression: S::new().row().w(300.).gap(0., 8.).
#[derive(Clone, Debug, Default)]
pub struct S(pub LayoutStyle);

impl S {
    pub fn new() -> S {
        S::default()
    }
    pub fn row(self) -> S {
        self.dir(FlexDirection::Row)
    }
    pub fn col(self) -> S {
        self.dir(FlexDirection::Column)
    }
    pub fn dir(mut self, d: FlexDirection) -> S {
        self.0.flex_direction = d;
        self
    }
    pub fn wrap(mut self) -> S {
        self.0.flex_wrap = FlexWrap::Wrap;
        self
    }
    pub fn w(self, v: f32) -> S {
        self.wl(Length::Px(v))
    }
    pub fn wl(mut self, l: Length) -> S {
        self.0.width = l;
        self
    }
    pub fn h(self, v: f32) -> S {
        self.hl(Length::Px(v))
    }
    pub fn hl(mut self, l: Length) -> S {
        self.0.height = l;
        self
    }
    pub fn size(self, w: f32, h: f32) -> S {
        self.w(w).h(h)
    }
    pub fn min_w(mut self, l: Length) -> S {
        self.0.min_width = l;
        self
    }
    pub fn max_w(mut self, l: Length) -> S {
        self.0.max_width = l;
        self
    }
    pub fn min_h(mut self, l: Length) -> S {
        self.0.min_height = l;
        self
    }
    pub fn max_h(mut self, l: Length) -> S {
        self.0.max_height = l;
        self
    }
    pub fn grow(mut self, v: f32) -> S {
        self.0.flex_grow = v;
        self
    }
    pub fn shrink(mut self, v: f32) -> S {
        self.0.flex_shrink = v;
        self
    }
    pub fn basis(self, v: f32) -> S {
        self.basis_l(Length::Px(v))
    }
    pub fn basis_l(mut self, l: Length) -> S {
        self.0.flex_basis = l;
        self
    }
    pub fn justify(mut self, j: JustifyContent) -> S {
        self.0.justify_content = j;
        self
    }
    pub fn items(mut self, a: AlignItems) -> S {
        self.0.align_items = a;
        self
    }
    pub fn self_(mut self, a: AlignItems) -> S {
        self.0.align_self = a;
        self
    }
    pub fn content(mut self, a: AlignContent) -> S {
        self.0.align_content = a;
        self
    }
    pub fn margin_l(mut self, m: LengthEdges) -> S {
        self.0.margin = m;
        self
    }
    pub fn margin(self, top: f32, right: f32, bottom: f32, left: f32) -> S {
        self.margin_l(LengthEdges::new(
            Length::Px(top),
            Length::Px(right),
            Length::Px(bottom),
            Length::Px(left),
        ))
    }
    pub fn pad(self, v: f32) -> S {
        self.pad_e(Edges::all(v))
    }
    pub fn pad_e(mut self, e: Edges) -> S {
        self.0.padding = e;
        self
    }
    pub fn border(mut self, v: f32) -> S {
        self.0.border = Edges::all(v);
        self
    }
    pub fn gap(mut self, row_gap: f32, column_gap: f32) -> S {
        self.0.row_gap = row_gap;
        self.0.column_gap = column_gap;
        self
    }
    pub fn absolute_at(mut self, inset: LengthEdges) -> S {
        self.0.position = PositionType::Absolute;
        self.0.inset = inset;
        self
    }
    pub fn absolute(self) -> S {
        self.absolute_at(LengthEdges::auto_edges())
    }
    pub fn overflow(mut self, o: Overflow) -> S {
        self.0.overflow_x = o;
        self.0.overflow_y = o;
        self
    }
    pub fn none(mut self) -> S {
        self.0.display = Display::None;
        self
    }
    pub fn ratio(mut self, r: f32) -> S {
        self.0.aspect_ratio = Some(r);
        self
    }
}

pub fn px(v: f32) -> Length {
    Length::Px(v)
}
pub fn pct(v: f32) -> Length {
    Length::Percent(v)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeasureCall {
    pub known_width: Option<f32>,
    pub known_height: Option<f32>,
    pub available_width: AvailableSpace,
    pub available_height: AvailableSpace,
}

/// A fake paragraph as CSS lays out a block of text: words of the given widths with a space of 10
/// between them, 20 px a line; as wide as its longest word for min-content, its one line for
/// max-content, and in a definite space fit-content, wrapped greedily at that width.
#[derive(Clone, Debug, Default)]
pub struct Paragraph {
    pub words: Vec<f32>,
    pub log: Option<Rc<RefCell<Vec<MeasureCall>>>>,
}

impl Paragraph {
    pub fn measure(
        &self,
        kw: Option<f32>,
        kh: Option<f32>,
        aw: AvailableSpace,
        ah: AvailableSpace,
    ) -> Size {
        if let Some(log) = &self.log {
            log.borrow_mut().push(MeasureCall {
                known_width: kw,
                known_height: kh,
                available_width: aw,
                available_height: ah,
            });
        }
        let (space, line_height) = (10.0f32, 20.0f32);
        let mut min_content = 0.0f32;
        let mut max_content = 0.0f32;
        for &w in &self.words {
            min_content = min_content.max(w);
            max_content += if max_content > 0.0 { space } else { 0.0 } + w;
        }
        let width = match (kw, aw) {
            (Some(k), _) => k,
            (None, AvailableSpace::Definite(a)) => max_content.min(min_content.max(a)),
            (None, AvailableSpace::MinContent) => min_content,
            (None, AvailableSpace::MaxContent) => max_content,
        };
        let mut line = -1.0f32;
        let mut lines = 0;
        for &w in &self.words {
            if line >= 0.0 && line + space + w <= width + 1e-3 {
                line += space + w;
            } else {
                line = w;
                lines += 1;
            }
        }
        size(width, kh.unwrap_or(lines as f32 * line_height))
    }
}

pub fn words_of(widths: Vec<f32>) -> MeasureFunction {
    let p = Paragraph {
        words: widths,
        log: None,
    };
    Box::new(move |kw, kh, aw, ah| p.measure(kw, kh, aw, ah))
}

/// `count` words of `width` px.
pub fn words(count: usize, width: f32) -> MeasureFunction {
    words_of(vec![width; count])
}

pub fn logged_words(
    count: usize,
    width: f32,
    log: Rc<RefCell<Vec<MeasureCall>>>,
) -> MeasureFunction {
    let p = Paragraph {
        words: vec![width; count],
        log: Some(log),
    };
    Box::new(move |kw, kh, aw, ah| p.measure(kw, kh, aw, ah))
}

/// A scene in the notation the browser harness reads too: a node is `(css | children…)`, a leaf
/// `(css)`, a text `[word widths | css]`; css is the subset of CSS the engine supports.
pub struct SceneParser<'e> {
    e: &'e mut LayoutEngine,
    text: Vec<u8>,
    at: usize,
    /// The nodes in the order the browser lists them.
    pub preorder: Vec<NodeId>,
    pub error: String,
    /// Texts with a measure key (their words' widths): the memo keeps them.
    pub key_leaves: bool,
}

impl<'e> SceneParser<'e> {
    pub fn new(e: &'e mut LayoutEngine, spec: &str) -> Self {
        SceneParser {
            e,
            text: spec.as_bytes().to_vec(),
            at: 0,
            preorder: Vec::new(),
            error: String::new(),
            key_leaves: false,
        }
    }

    pub fn parse(&mut self) -> NodeId {
        let root = self.node();
        self.skip_spaces();
        if self.at < self.text.len() {
            self.fail("trailing text");
        }
        root
    }

    fn fail(&mut self, why: &str) {
        if self.error.is_empty() {
            self.error = format!("{why} at {}", self.at);
        }
    }
    fn skip_spaces(&mut self) {
        while self.at < self.text.len() && self.text[self.at] == b' ' {
            self.at += 1;
        }
    }
    fn until(&mut self, stops: &[u8]) -> String {
        let start = self.at;
        while self.at < self.text.len() && !stops.contains(&self.text[self.at]) {
            self.at += 1;
        }
        String::from_utf8_lossy(&self.text[start..self.at]).into_owned()
    }

    fn node(&mut self) -> NodeId {
        self.skip_spaces();
        if self.at >= self.text.len() {
            self.fail("unexpected end");
            return NO_NODE;
        }
        let open = self.text[self.at];
        self.at += 1;
        let slot = self.preorder.len();
        self.preorder.push(NO_NODE);
        let id = if open == b'[' {
            let widths: Vec<f32> = self
                .until(b"|]")
                .split_whitespace()
                .filter_map(|w| w.parse().ok())
                .collect();
            self.at += 1; // |
            let css = self.until(b"]");
            let s = self.style(&css);
            self.at += 1;
            if self.key_leaves {
                let mut key = widths.len() as u64;
                for w in &widths {
                    key = key
                        .wrapping_mul(1000003)
                        .wrapping_add((w * 64.0).round() as i64 as u64);
                }
                self.e.new_leaf_keyed(&s, words_of(widths), key)
            } else {
                self.e.new_leaf(&s, Some(words_of(widths)))
            }
        } else if open == b'(' {
            let css = self.until(b"|)");
            let s = self.style(&css);
            let mut children = Vec::new();
            if self.at < self.text.len() && self.text[self.at] == b'|' {
                self.at += 1;
                self.skip_spaces();
                while self.at < self.text.len() && self.text[self.at] != b')' {
                    children.push(self.node());
                    self.skip_spaces();
                }
            }
            self.at += 1;
            self.e.new_node(&s, &children)
        } else {
            self.fail("expected ( or [");
            NO_NODE
        };
        self.preorder[slot] = id;
        id
    }

    fn length(v: &str) -> Length {
        if v == "auto" {
            return Length::Auto;
        }
        let number: f32 = v
            .trim_end_matches("px")
            .trim_end_matches('%')
            .parse()
            .unwrap_or(0.0);
        if v.ends_with('%') {
            Length::Percent(number)
        } else {
            Length::Px(number)
        }
    }

    /// CSS's one to four values: top, right, bottom, left.
    fn edges(v: &str) -> LengthEdges {
        let mut l: Vec<Length> = v.split_whitespace().map(Self::length).collect();
        while l.len() < 4 {
            let next = match l.len() {
                3 => l[1],
                _ => l[0],
            };
            l.push(next);
        }
        LengthEdges::new(l[0], l[1], l[2], l[3])
    }

    fn px_edges(v: &str) -> Edges {
        let l = Self::edges(v);
        let value = |l: Length| match l {
            Length::Px(v) | Length::Percent(v) => v,
            Length::Auto => 0.0,
        };
        Edges::new(value(l.top), value(l.right), value(l.bottom), value(l.left))
    }

    fn value(l: Length) -> f32 {
        match l {
            Length::Px(v) | Length::Percent(v) => v,
            Length::Auto => 0.0,
        }
    }

    fn align(v: &str) -> AlignItems {
        match v {
            "flex-start" | "start" => AlignItems::FlexStart,
            "flex-end" | "end" => AlignItems::FlexEnd,
            "center" => AlignItems::Center,
            "baseline" => AlignItems::Baseline,
            "auto" => AlignItems::Auto,
            _ => AlignItems::Stretch,
        }
    }

    fn style(&mut self, css: &str) -> LayoutStyle {
        let mut s = LayoutStyle::default();
        for declaration in css.split(';') {
            let Some(colon) = declaration.find(':') else {
                if !declaration.trim().is_empty() {
                    self.fail(&format!("bad declaration {declaration}"));
                }
                continue;
            };
            let name = declaration[..colon].trim();
            let v = declaration[colon + 1..].trim();
            match name {
                "display" => {
                    s.display = if v == "none" {
                        Display::None
                    } else {
                        Display::Flex
                    }
                }
                "position" => {
                    s.position = if v == "absolute" {
                        PositionType::Absolute
                    } else {
                        PositionType::Relative
                    }
                }
                "flex-direction" => {
                    s.flex_direction = match v {
                        "column" => FlexDirection::Column,
                        "row-reverse" => FlexDirection::RowReverse,
                        "column-reverse" => FlexDirection::ColumnReverse,
                        _ => FlexDirection::Row,
                    }
                }
                "flex-wrap" => {
                    s.flex_wrap = if v == "wrap" {
                        FlexWrap::Wrap
                    } else {
                        FlexWrap::NoWrap
                    }
                }
                "justify-content" => {
                    s.justify_content = match v {
                        "flex-end" => JustifyContent::FlexEnd,
                        "center" => JustifyContent::Center,
                        "space-between" => JustifyContent::SpaceBetween,
                        "space-around" => JustifyContent::SpaceAround,
                        "space-evenly" => JustifyContent::SpaceEvenly,
                        _ => JustifyContent::FlexStart,
                    }
                }
                "align-items" => s.align_items = Self::align(v),
                "align-self" => s.align_self = Self::align(v),
                "align-content" => {
                    s.align_content = match v {
                        "flex-start" => AlignContent::FlexStart,
                        "flex-end" => AlignContent::FlexEnd,
                        "center" => AlignContent::Center,
                        "space-between" => AlignContent::SpaceBetween,
                        "space-around" => AlignContent::SpaceAround,
                        _ => AlignContent::Stretch,
                    }
                }
                "flex-grow" => s.flex_grow = v.parse().unwrap_or(0.0),
                "flex-shrink" => s.flex_shrink = v.parse().unwrap_or(1.0),
                "flex-basis" => s.flex_basis = Self::length(v),
                "width" => s.width = Self::length(v),
                "height" => s.height = Self::length(v),
                "min-width" => s.min_width = Self::length(v),
                "min-height" => s.min_height = Self::length(v),
                "max-width" => s.max_width = Self::length(v),
                "max-height" => s.max_height = Self::length(v),
                "aspect-ratio" => s.aspect_ratio = v.parse().ok(),
                "margin" => s.margin = Self::edges(v),
                "margin-top" => s.margin.top = Self::length(v),
                "margin-right" => s.margin.right = Self::length(v),
                "margin-bottom" => s.margin.bottom = Self::length(v),
                "margin-left" => s.margin.left = Self::length(v),
                "padding" => s.padding = Self::px_edges(v),
                "padding-top" => s.padding.top = Self::value(Self::length(v)),
                "padding-right" => s.padding.right = Self::value(Self::length(v)),
                "padding-bottom" => s.padding.bottom = Self::value(Self::length(v)),
                "padding-left" => s.padding.left = Self::value(Self::length(v)),
                "border-width" => s.border = Self::px_edges(v),
                "row-gap" => s.row_gap = Self::value(Self::length(v)),
                "column-gap" => s.column_gap = Self::value(Self::length(v)),
                "top" => s.inset.top = Self::length(v),
                "right" => s.inset.right = Self::length(v),
                "bottom" => s.inset.bottom = Self::length(v),
                "left" => s.inset.left = Self::length(v),
                "overflow" => {
                    let o = match v {
                        "visible" => Overflow::Visible,
                        "hidden" => Overflow::Hidden,
                        _ => Overflow::Scroll,
                    };
                    s.overflow_x = o;
                    s.overflow_y = o;
                }
                _ => self.fail(&format!("unknown property {name}")),
            }
        }
        s
    }
}

/// A row of browserScenes_data(): the window, the scene, every node's border box (x, y, w, h) in
/// document order as Chromium laid it out.
#[derive(Clone, Debug)]
pub struct BrowserScene {
    pub name: String,
    pub width: f32,
    pub height: f32,
    pub scene: String,
    pub rects: Vec<f32>,
}

/// The C++ test's rows of browserScenes_data(), read from its source.
pub fn browser_scenes() -> Vec<BrowserScene> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/atrament/layout/tst_atrament_layout.cpp");
    let source = std::fs::read_to_string(path).expect("the C++ layout test");
    let start = source
        .find("void TestAtramentLayout::browserScenes_data()")
        .expect("browserScenes_data");
    let end = start + source[start..].find("// clang-format on").expect("its end");
    let body = &source[start..end];
    let mut scenes = Vec::new();
    for row in body.split("QTest::newRow(").skip(1) {
        let name = row[1..row[1..].find('"').expect("a name") + 1].to_string();
        let after = &row[row.find(')').expect("the name's end") + 1..];
        let numbers: Vec<f32> = after
            .split("<<")
            .skip(1)
            .take(2)
            .map(|v| v.trim().trim_end_matches('f').parse().expect("the window"))
            .collect();
        // QStringLiteral("…" "…"): the literals concatenated.
        let lit = &after[after.find("QStringLiteral(").expect("the scene") + 15..];
        let lit = &lit[..lit
            .find(")\n")
            .or_else(|| lit.find(")\r"))
            .unwrap_or(lit.len())];
        let mut scene = String::new();
        let mut rest = lit;
        while let Some(q) = rest.find('"') {
            let close = rest[q + 1..].find('"').expect("a closing quote") + q + 1;
            scene.push_str(&rest[q + 1..close]);
            rest = &rest[close + 1..];
            if rest.trim_start().starts_with(')') {
                break;
            }
        }
        let list = &after[after.find("QList<float>{").expect("the rects") + 13..];
        let list = &list[..list.find('}').expect("their end")];
        let rects = list
            .split(',')
            .map(|v| v.trim().trim_end_matches('f').parse().expect("a number"))
            .collect();
        scenes.push(BrowserScene {
            name,
            width: numbers[0],
            height: numbers[1],
            scene,
            rects,
        });
    }
    scenes
}
