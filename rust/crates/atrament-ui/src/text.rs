//! Text elements (`ui/text.h`): a paragraph in one style, measured through the window's text
//! system (a layout leaf whose size is its wrapped text's), painted as monochrome glyph sprites
//! from the glyph atlas, with a label node in the semantic tree.

use std::cell::RefCell;
use std::rc::Rc;

use atrament_base::{Color, Rect, Size, rgb};
use atrament_layout::{AvailableSpace, LayoutStyle, NodeId};
use atrament_scene::MonochromeSprite;
use atrament_text::{FontRun, FontStyle, FontWeight, NO_FACE, ParagraphStyle, TextSystem};

use crate::element::Element;
use crate::semantics::Role;
use crate::window::Window;

#[derive(Clone, Debug)]
pub struct Text {
    text: String,
    family: String,
    size: f32,
    weight: FontWeight,
    style: FontStyle,
    color: Color,
    wrap: bool,
    role: Role,
}

/// A paragraph of `text` in Brulion Inter, 14 px, wrapping to its width.
pub fn text(text: impl Into<String>) -> Text {
    Text {
        text: text.into(),
        family: "Brulion Inter".to_string(),
        size: 14.0,
        weight: FontWeight::NORMAL,
        style: FontStyle::Normal,
        color: rgb(0x202020),
        wrap: true,
        role: Role::Label,
    }
}

impl Text {
    pub fn size(mut self, px: f32) -> Self {
        self.size = px;
        self
    }
    pub fn family(mut self, family: &str) -> Self {
        self.family = family.to_string();
        self
    }
    pub fn bold(mut self) -> Self {
        self.weight = FontWeight::BOLD;
        self
    }
    pub fn weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }
    pub fn italic(mut self) -> Self {
        self.style = FontStyle::Italic;
        self
    }
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }
    /// One line, never wrapped.
    pub fn nowrap(mut self) -> Self {
        self.wrap = false;
        self
    }
    /// A heading to a screen reader, not a plain label.
    pub fn heading(mut self) -> Self {
        self.role = Role::Heading;
        self
    }

    fn runs(&self, system: &TextSystem) -> [FontRun; 1] {
        let face = system
            .fonts()
            .match_family(&self.family, self.weight, self.style);
        [FontRun {
            length: self.text.len(),
            face: if face == NO_FACE { 0 } else { face },
            font_size: self.size,
            ..Default::default()
        }]
    }
}

fn measure(
    system: &Rc<RefCell<TextSystem>>,
    text: &str,
    runs: &[FontRun],
    wrap: bool,
    known_width: Option<f32>,
    available: AvailableSpace,
) -> Size {
    let mut system = system.borrow_mut();
    let width = known_width.or(match available {
        AvailableSpace::Definite(w) if wrap => Some(w),
        _ => None,
    });
    let style = |wrap_width| ParagraphStyle {
        wrap_width,
        ..Default::default()
    };
    let mut layout = system.layout(text, runs, &style(if wrap { width } else { None }));
    if wrap && known_width.is_none() && available == AvailableSpace::MinContent {
        let min = layout.min_content_width();
        layout = system.layout(text, runs, &style(Some(min)));
    }
    Size {
        width: known_width.unwrap_or(layout.size().width.ceil()),
        height: layout.size().height.ceil(),
    }
}

impl Element for Text {
    fn request_layout(&mut self, window: &mut Window) -> NodeId {
        let system = window.text_system();
        let runs = self.runs(&system.borrow());
        let (text, wrap) = (self.text.clone(), self.wrap);
        let measure_fn = Box::new(move |known_width: Option<f32>, _: Option<f32>, width, _| {
            measure(&system, &text, &runs, wrap, known_width, width)
        });
        window
            .layout_engine()
            .new_leaf(&LayoutStyle::default(), Some(measure_fn))
    }

    fn paint(&mut self, bounds: Rect, window: &mut Window) {
        let system = window.text_system();
        let layout = {
            let mut system = system.borrow_mut();
            let runs = self.runs(&system);
            let wrap_width = if self.wrap {
                Some(bounds.width())
            } else {
                None
            };
            system.layout(
                &self.text,
                &runs,
                &ParagraphStyle {
                    wrap_width,
                    ..Default::default()
                },
            )
        };
        let s = window.scale();
        for g in layout.glyphs() {
            let x = (bounds.left() + g.position.x) * s;
            let y = (bounds.top() + g.position.y) * s;
            let px = x.floor();
            let subpixel = (((x - px) * 4.0).floor() as i32).clamp(0, 3);
            let image = window.glyph(g.face, g.glyph, g.font_size * s, subpixel);
            let Some(image) = image.filter(|i| !i.tile.is_empty()) else {
                continue;
            };
            window.insert(MonochromeSprite {
                bounds: Rect::from_xywh(
                    px + image.left as f32,
                    y.round() + image.top as f32,
                    image.tile.width as f32,
                    image.tile.height as f32,
                ),
                color: self.color,
                tile: image.tile,
                ..Default::default()
            });
        }
        window.begin_semantics(self.role, self.text.clone(), bounds, None);
        window.end_semantics();
    }
}
