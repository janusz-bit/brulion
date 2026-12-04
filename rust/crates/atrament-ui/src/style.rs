//! Styles (`ui/style.h`, docs/ATRAMENT.md D14): what an element looks like — its layout
//! (atrament-layout), its box (background, border, corners, shadows, opacity), its cursor, and the
//! text style its descendants inherit. [`Styled`] gives every element GPUI's builder methods,
//! Tailwind's names in snake_case: `div().flex_col().gap(8.0).p(12.0).bg(c).rounded(10.0)`.

use atrament_base::{BLACK, Color, Corners, Edges, Point, rgba};
use atrament_layout::{
    AlignContent, AlignItems, Display, FlexDirection, FlexWrap, JustifyContent, LayoutStyle,
    Length, LengthEdges, Overflow, PositionType,
};
use atrament_scene::Background;
use atrament_text::{FontStyle, FontWeight, TextAlign};

use crate::platform::CursorStyle;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoxShadow {
    pub color: Color,
    pub offset: Point,
    pub blur_radius: f32,
    pub spread_radius: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhiteSpace {
    #[default]
    Normal,
    NoWrap,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnderlineStyle {
    /// Transparent: the text's colour.
    pub color: Color,
    pub thickness: f32,
    pub wavy: bool,
}

impl Default for UnderlineStyle {
    fn default() -> Self {
        UnderlineStyle {
            color: Color::default(),
            thickness: 1.0,
            wavy: false,
        }
    }
}

/// How far a text background reaches up and down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextBackgroundExtent {
    /// The text's fonts: their ascent above the baseline, their descent below.
    #[default]
    Glyphs,
    /// The whole line box.
    Line,
}

/// A shape drawn under a span's glyphs (a chip's pill, inline code's box, a highlight): one
/// rounded rectangle per line the span shows on. Adjacent pieces with equal backgrounds are one
/// shape; `group` tells two adjacent shapes of one look apart.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextBackground {
    pub color: Color,
    pub radius: f32,
    /// Round ends: the radius is half the height.
    pub pill: bool,
    pub padding_x: f32,
    /// In from the extent at the top and the bottom (negative: out).
    pub inset: f32,
    pub extent: TextBackgroundExtent,
    pub group: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub font_family: String,
    pub font_size: f32,
    pub font_weight: FontWeight,
    pub font_style: FontStyle,
    pub color: Color,
    /// px; 0 with `line_height_scale` 0: the font's own.
    pub line_height: f32,
    /// × font_size when > 0 (and line_height is 0).
    pub line_height_scale: f32,
    pub align: TextAlign,
    pub white_space: WhiteSpace,
    /// At most so many lines, the last ending with "…" (0: all; CSS's `line-clamp`).
    pub max_lines: usize,
    pub underline: Option<UnderlineStyle>,
    pub strikethrough: bool,
    pub background: Option<TextBackground>,
    pub font_features: String,
    pub overline: bool,
    /// Raised above the baseline by this many px (negative: lowered).
    pub baseline_shift: f32,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            font_family: "Inter".to_string(),
            font_size: 14.0,
            font_weight: FontWeight::NORMAL,
            font_style: FontStyle::Normal,
            color: BLACK,
            line_height: 0.0,
            line_height_scale: 0.0,
            align: TextAlign::Left,
            white_space: WhiteSpace::Normal,
            max_lines: 0,
            underline: None,
            strikethrough: false,
            background: None,
            font_features: String::new(),
            overline: false,
            baseline_shift: 0.0,
        }
    }
}

impl TextStyle {
    pub fn resolved_line_height(&self) -> f32 {
        if self.line_height > 0.0 {
            self.line_height
        } else if self.line_height_scale > 0.0 {
            self.line_height_scale * self.font_size
        } else {
            0.0
        }
    }
    pub fn paint_style(&self) -> TextPaintStyle {
        TextPaintStyle {
            color: self.color,
            underline: self.underline,
            strikethrough: self.strikethrough,
            background: self.background,
            overline: self.overline,
        }
    }
}

/// How a run of text is painted (a layout's glyphs carry an index into a list of these).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextPaintStyle {
    pub color: Color,
    pub underline: Option<UnderlineStyle>,
    pub strikethrough: bool,
    pub background: Option<TextBackground>,
    pub overline: bool,
}

impl Default for TextPaintStyle {
    fn default() -> Self {
        TextPaintStyle {
            color: BLACK,
            underline: None,
            strikethrough: false,
            background: None,
            overline: false,
        }
    }
}

/// Partial text style: what an element sets for its descendants.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextStyleRefinement {
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    pub font_weight: Option<FontWeight>,
    pub font_style: Option<FontStyle>,
    pub color: Option<Color>,
    pub line_height: Option<f32>,
    pub line_height_scale: Option<f32>,
    pub align: Option<TextAlign>,
    pub white_space: Option<WhiteSpace>,
    pub max_lines: Option<usize>,
    pub underline: Option<Option<UnderlineStyle>>,
    pub strikethrough: Option<bool>,
    pub background: Option<Option<TextBackground>>,
    pub font_features: Option<String>,
    pub overline: Option<bool>,
    pub baseline_shift: Option<f32>,
}

impl TextStyleRefinement {
    pub fn is_empty(&self) -> bool {
        *self == TextStyleRefinement::default()
    }
    pub fn apply_to(&self, s: &mut TextStyle) {
        if let Some(f) = &self.font_family {
            s.font_family.clone_from(f);
        }
        if let Some(v) = self.font_size {
            s.font_size = v;
        }
        if let Some(v) = self.font_weight {
            s.font_weight = v;
        }
        if let Some(v) = self.font_style {
            s.font_style = v;
        }
        if let Some(v) = self.color {
            s.color = v;
        }
        if let Some(v) = self.line_height {
            s.line_height = v;
            s.line_height_scale = 0.0;
        }
        if let Some(v) = self.line_height_scale {
            s.line_height_scale = v;
            s.line_height = 0.0;
        }
        if let Some(v) = self.align {
            s.align = v;
        }
        if let Some(v) = self.white_space {
            s.white_space = v;
        }
        if let Some(v) = self.max_lines {
            s.max_lines = v;
        }
        if let Some(v) = self.underline {
            s.underline = v;
        }
        if let Some(v) = self.strikethrough {
            s.strikethrough = v;
        }
        if let Some(v) = self.background {
            s.background = v;
        }
        if let Some(v) = &self.font_features {
            s.font_features.clone_from(v);
        }
        if let Some(v) = self.overline {
            s.overline = v;
        }
        if let Some(v) = self.baseline_shift {
            s.baseline_shift = v;
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub layout: LayoutStyle,
    pub background: Option<Background>,
    pub border_color: Color,
    pub corner_radii: Corners,
    pub shadows: Vec<BoxShadow>,
    pub opacity: f32,
    pub cursor: Option<CursorStyle>,
    pub text: TextStyleRefinement,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            layout: LayoutStyle::default(),
            background: None,
            border_color: Color::default(),
            corner_radii: Corners::default(),
            shadows: Vec::new(),
            opacity: 1.0,
            cursor: None,
            text: TextStyleRefinement::default(),
        }
    }
}

impl Style {
    /// At most three, as the C++ keeps.
    pub fn add_shadow(&mut self, s: BoxShadow) {
        if self.shadows.len() < 3 {
            self.shadows.push(s);
        }
    }
}

pub const fn px(v: f32) -> Length {
    Length::Px(v)
}
pub const fn pct(v: f32) -> Length {
    Length::Percent(v)
}

macro_rules! setters {
    ($($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) => |$s:ident| $body:expr;)*) => {
        $(
            $(#[$doc])*
            fn $name(mut self, $($arg: $ty),*) -> Self
            where
                Self: Sized,
            {
                let $s = self.style_mut();
                $body;
                self
            }
        )*
    };
}

/// GPUI's builder methods over an element's [`Style`].
pub trait Styled {
    fn style_mut(&mut self) -> &mut Style;

    setters! {
        flex() => |s| s.layout.display = Display::Flex;
        hidden() => |s| s.layout.display = Display::None;
        flex_row() => |s| s.layout.flex_direction = FlexDirection::Row;
        flex_col() => |s| s.layout.flex_direction = FlexDirection::Column;
        flex_row_reverse() => |s| s.layout.flex_direction = FlexDirection::RowReverse;
        flex_col_reverse() => |s| s.layout.flex_direction = FlexDirection::ColumnReverse;
        flex_wrap() => |s| s.layout.flex_wrap = FlexWrap::Wrap;
        flex_grow(g: f32) => |s| s.layout.flex_grow = g;
        flex_shrink(f: f32) => |s| s.layout.flex_shrink = f;
        flex_shrink_0() => |s| s.layout.flex_shrink = 0.0;
        flex_basis(l: Length) => |s| s.layout.flex_basis = l;
        /// flex: 1 1 0%
        flex_1() => |s| { s.layout.flex_grow = 1.0; s.layout.flex_shrink = 1.0; s.layout.flex_basis = Length::Percent(0.0) };
        flex_none() => |s| { s.layout.flex_grow = 0.0; s.layout.flex_shrink = 0.0 };
        items_start() => |s| s.layout.align_items = AlignItems::FlexStart;
        items_end() => |s| s.layout.align_items = AlignItems::FlexEnd;
        items_center() => |s| s.layout.align_items = AlignItems::Center;
        items_stretch() => |s| s.layout.align_items = AlignItems::Stretch;
        items_baseline() => |s| s.layout.align_items = AlignItems::Baseline;
        self_start() => |s| s.layout.align_self = AlignItems::FlexStart;
        self_end() => |s| s.layout.align_self = AlignItems::FlexEnd;
        self_center() => |s| s.layout.align_self = AlignItems::Center;
        self_stretch() => |s| s.layout.align_self = AlignItems::Stretch;
        justify_start() => |s| s.layout.justify_content = JustifyContent::FlexStart;
        justify_end() => |s| s.layout.justify_content = JustifyContent::FlexEnd;
        justify_center() => |s| s.layout.justify_content = JustifyContent::Center;
        justify_between() => |s| s.layout.justify_content = JustifyContent::SpaceBetween;
        justify_around() => |s| s.layout.justify_content = JustifyContent::SpaceAround;
        justify_evenly() => |s| s.layout.justify_content = JustifyContent::SpaceEvenly;
        content_start() => |s| s.layout.align_content = AlignContent::FlexStart;
        content_center() => |s| s.layout.align_content = AlignContent::Center;
        content_between() => |s| s.layout.align_content = AlignContent::SpaceBetween;
        gap(g: f32) => |s| { s.layout.row_gap = g; s.layout.column_gap = g };
        gap_x(g: f32) => |s| s.layout.column_gap = g;
        gap_y(g: f32) => |s| s.layout.row_gap = g;
        w(v: f32) => |s| s.layout.width = Length::Px(v);
        w_len(l: Length) => |s| s.layout.width = l;
        h(v: f32) => |s| s.layout.height = Length::Px(v);
        h_len(l: Length) => |s| s.layout.height = l;
        size(v: f32) => |s| { s.layout.width = Length::Px(v); s.layout.height = Length::Px(v) };
        w_full() => |s| s.layout.width = Length::Percent(100.0);
        h_full() => |s| s.layout.height = Length::Percent(100.0);
        size_full() => |s| { s.layout.width = Length::Percent(100.0); s.layout.height = Length::Percent(100.0) };
        min_w(v: f32) => |s| s.layout.min_width = Length::Px(v);
        min_h(v: f32) => |s| s.layout.min_height = Length::Px(v);
        max_w(v: f32) => |s| s.layout.max_width = Length::Px(v);
        max_h(v: f32) => |s| s.layout.max_height = Length::Px(v);
        min_w_0() => |s| s.layout.min_width = Length::Px(0.0);
        aspect_ratio(r: f32) => |s| s.layout.aspect_ratio = Some(r);
        p(v: f32) => |s| s.layout.padding = Edges::all(v);
        px(v: f32) => |s| { s.layout.padding.left = v; s.layout.padding.right = v };
        py(v: f32) => |s| { s.layout.padding.top = v; s.layout.padding.bottom = v };
        pt(v: f32) => |s| s.layout.padding.top = v;
        pr(v: f32) => |s| s.layout.padding.right = v;
        pb(v: f32) => |s| s.layout.padding.bottom = v;
        pl(v: f32) => |s| s.layout.padding.left = v;
        m(v: f32) => |s| s.layout.margin = LengthEdges::all(Length::Px(v));
        mx(v: f32) => |s| { s.layout.margin.left = Length::Px(v); s.layout.margin.right = Length::Px(v) };
        my(v: f32) => |s| { s.layout.margin.top = Length::Px(v); s.layout.margin.bottom = Length::Px(v) };
        mt(v: f32) => |s| s.layout.margin.top = Length::Px(v);
        mr(v: f32) => |s| s.layout.margin.right = Length::Px(v);
        mb(v: f32) => |s| s.layout.margin.bottom = Length::Px(v);
        ml(v: f32) => |s| s.layout.margin.left = Length::Px(v);
        mx_auto() => |s| { s.layout.margin.left = Length::Auto; s.layout.margin.right = Length::Auto };
        ml_auto() => |s| s.layout.margin.left = Length::Auto;
        relative() => |s| s.layout.position = PositionType::Relative;
        absolute() => |s| s.layout.position = PositionType::Absolute;
        top(v: f32) => |s| s.layout.inset.top = Length::Px(v);
        right(v: f32) => |s| s.layout.inset.right = Length::Px(v);
        bottom(v: f32) => |s| s.layout.inset.bottom = Length::Px(v);
        left(v: f32) => |s| s.layout.inset.left = Length::Px(v);
        inset(v: f32) => |s| s.layout.inset = LengthEdges::all(Length::Px(v));
        overflow_hidden() => |s| { s.layout.overflow_x = Overflow::Hidden; s.layout.overflow_y = Overflow::Hidden };
        overflow_x_hidden() => |s| s.layout.overflow_x = Overflow::Hidden;
        overflow_y_hidden() => |s| s.layout.overflow_y = Overflow::Hidden;
        overflow_scroll() => |s| { s.layout.overflow_x = Overflow::Scroll; s.layout.overflow_y = Overflow::Scroll };
        overflow_x_scroll() => |s| s.layout.overflow_x = Overflow::Scroll;
        overflow_y_scroll() => |s| s.layout.overflow_y = Overflow::Scroll;
        bg(c: Color) => |s| s.background = Some(Background::solid(c));
        background(b: Background) => |s| s.background = Some(b);
        border(w: f32) => |s| s.layout.border = Edges::all(w);
        border_t(w: f32) => |s| s.layout.border.top = w;
        border_r(w: f32) => |s| s.layout.border.right = w;
        border_b(w: f32) => |s| s.layout.border.bottom = w;
        border_l(w: f32) => |s| s.layout.border.left = w;
        border_color(c: Color) => |s| s.border_color = c;
        rounded(r: f32) => |s| s.corner_radii = Corners::all(r);
        rounded_full() => |s| s.corner_radii = Corners::all(1e6);
        rounded_t(r: f32) => |s| { s.corner_radii.top_left = r; s.corner_radii.top_right = r };
        rounded_b(r: f32) => |s| { s.corner_radii.bottom_left = r; s.corner_radii.bottom_right = r };
        shadow(b: BoxShadow) => |s| s.add_shadow(b);
        shadow_sm() => |s| s.add_shadow(BoxShadow { color: rgba(0x0000001f), offset: Point { x: 0.0, y: 1.0 }, blur_radius: 2.0, spread_radius: 0.0 });
        shadow_md() => |s| {
            s.add_shadow(BoxShadow { color: rgba(0x0000001a), offset: Point { x: 0.0, y: 4.0 }, blur_radius: 6.0, spread_radius: -1.0 });
            s.add_shadow(BoxShadow { color: rgba(0x00000014), offset: Point { x: 0.0, y: 2.0 }, blur_radius: 4.0, spread_radius: -2.0 })
        };
        shadow_lg() => |s| {
            s.add_shadow(BoxShadow { color: rgba(0x0000001a), offset: Point { x: 0.0, y: 10.0 }, blur_radius: 15.0, spread_radius: -3.0 });
            s.add_shadow(BoxShadow { color: rgba(0x0000000d), offset: Point { x: 0.0, y: 4.0 }, blur_radius: 6.0, spread_radius: -4.0 })
        };
        opacity(o: f32) => |s| s.opacity = o;
        cursor(c: CursorStyle) => |s| s.cursor = Some(c);
        cursor_pointer() => |s| s.cursor = Some(CursorStyle::PointingHand);
        cursor_text() => |s| s.cursor = Some(CursorStyle::IBeam);
        text_color(c: Color) => |s| s.text.color = Some(c);
        text_size(v: f32) => |s| s.text.font_size = Some(v);
        font_family(f: &str) => |s| s.text.font_family = Some(f.to_string());
        font_weight(w: u16) => |s| s.text.font_weight = Some(FontWeight(w));
        font_medium() => |s| s.text.font_weight = Some(FontWeight::MEDIUM);
        font_semibold() => |s| s.text.font_weight = Some(FontWeight::SEMI_BOLD);
        font_bold() => |s| s.text.font_weight = Some(FontWeight::BOLD);
        italic() => |s| s.text.font_style = Some(FontStyle::Italic);
        line_height(v: f32) => |s| s.text.line_height = Some(v);
        leading(scale: f32) => |s| s.text.line_height_scale = Some(scale);
        text_left() => |s| s.text.align = Some(TextAlign::Left);
        text_center() => |s| s.text.align = Some(TextAlign::Center);
        text_right() => |s| s.text.align = Some(TextAlign::Right);
        whitespace_nowrap() => |s| s.text.white_space = Some(WhiteSpace::NoWrap);
        /// At most `lines` lines of text, the last ending with "…" (0: all).
        line_clamp(lines: usize) => |s| s.text.max_lines = Some(lines);
        underline(u: UnderlineStyle) => |s| s.text.underline = Some(Some(u));
        line_through() => |s| s.text.strikethrough = Some(true);
        font_features(f: &str) => |s| s.text.font_features = Some(f.to_string());
    }

    /// Applies `f` when `condition` holds.
    fn when(self, condition: bool, f: impl FnOnce(Self) -> Self) -> Self
    where
        Self: Sized,
    {
        if condition { f(self) } else { self }
    }

    fn when_some<T>(self, value: Option<T>, f: impl FnOnce(Self, T) -> Self) -> Self
    where
        Self: Sized,
    {
        match value {
            Some(v) => f(self, v),
            None => self,
        }
    }

    /// Edits the style directly.
    fn style(mut self, f: impl FnOnce(&mut Style)) -> Self
    where
        Self: Sized,
    {
        f(self.style_mut());
        self
    }
}
