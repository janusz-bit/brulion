//! tst_atrament_vectorpaint's cases in Rust (`tests/atrament/ui/tst_atrament_vectorpaint.cpp`;
//! text offsets in UTF-8 bytes): vector paths, icons and the text decorations they came with,
//! painted by a window — `Window::fill_path` / `stroke_path` / `paint_icon` as path primitives,
//! pixels of the CPU renderer at scale 1 and 2, the transform, the content mask, an icon fitted
//! and snapped into its square, its outline reused across frames — and a Text's spans raising a
//! superscript (`baseline_shift`) and overlining a radicand (`overline`).

mod common;

use std::sync::Arc;

use atrament_base::{Pixel, Point, Rect, Size, TextRange, WHITE, pt, rgb};
use atrament_scene::{
    PathPrimitive, PathTransform, Primitive, StrokeStyle, VectorIcon, VectorPath,
};
use atrament_text::FontCollection;
use atrament_ui::testplatform::{TestPlatform, TestWindow};
use atrament_ui::*;

/// Inter and Brulion Math, as the C++ test loads them.
fn fonts() -> FontCollection {
    let dir = common::font_dir();
    let mut f = FontCollection::new();
    for file in ["ui/BrulionInter-Regular.ttf", "BrulionMath.otf"] {
        assert_eq!(f.add_font_file(dir.join(file)).len(), 1, "{file}");
    }
    f.set_fallback_families(&["Brulion Math", "Brulion Inter"]);
    f
}

type Paint = Arc<dyn Fn(Rect, &mut Window)>;

/// A view drawing whatever the test gives it: a 200 × 100 canvas, then a text with spans.
#[derive(Default)]
struct Painting {
    paint: Option<Paint>,
    text: String,
    spans: Vec<(TextRange, TextStyleRefinement)>,
    layout: TextLayoutHandle,
}

impl Render for Painting {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let paint = self.paint.clone();
        let mut t = text(self.text.clone()).track_layout(&self.layout);
        for (range, style) in &self.spans {
            t = t.span(*range, style.clone());
        }
        div()
            .size_full()
            .bg(WHITE)
            .flex_col()
            .child(
                canvas(move |b, w, _| {
                    if let Some(p) = &paint {
                        p(b, w);
                    }
                })
                .w(200.0)
                .h(100.0),
            )
            .child(
                div()
                    .p(10.0)
                    .text_size(20.0)
                    .line_height(40.0)
                    .font_family("Brulion Inter")
                    .child(t),
            )
    }
}

struct H {
    _platform: std::rc::Rc<TestPlatform>,
    app: App,
    tw: TestWindow,
    view: Entity<Painting>,
}

fn open(scale: f32, make: impl FnOnce() -> Painting) -> H {
    let platform = TestPlatform::new();
    let mut app = App::new(platform.clone(), fonts());
    let view = app.new_entity(|_| make());
    let tw = platform.open_window(
        &mut app,
        Size {
            width: 240.0,
            height: 200.0,
        },
        scale,
        view.view(),
    );
    tw.settle(&mut app);
    H {
        _platform: platform,
        app,
        tw,
        view,
    }
}

fn paths(h: &H) -> Vec<PathPrimitive> {
    h.app
        .window(h.tw.id)
        .expect("the window")
        .scene()
        .primitives()
        .iter()
        .filter_map(|p| match p {
            Primitive::Path(path) => Some(path.clone()),
            _ => None,
        })
        .collect()
}

fn width_of(w: f32) -> StrokeStyle {
    StrokeStyle {
        width: w,
        ..Default::default()
    }
}

fn dark(p: Pixel) -> bool {
    p.r < 80 && p.g < 80 && p.b < 80
}

fn white(p: Pixel) -> bool {
    p.r > 245 && p.g > 245 && p.b > 245
}

fn at(scale: f32, offset: Point) -> PathTransform {
    PathTransform { scale, offset }
}

#[test]
fn fill_and_stroke_in_pixels() {
    let h = open(1.0, || Painting {
        paint: Some(Arc::new(|b: Rect, w: &mut Window| {
            let mut square = VectorPath::new();
            square.add_rect(Rect::from_xywh(0.0, 0.0, 20.0, 20.0), 0.0, 0.0);
            w.fill_path(
                &square,
                &at(1.0, b.origin + pt(10.0, 10.0)),
                atrament_base::BLACK,
            );
            let mut line = VectorPath::new();
            line.move_to(pt(0.0, 0.0));
            line.line_to(pt(60.0, 0.0));
            // Twice the scale: a 4 px wide line, 120 px long, from (60, 50).
            w.stroke_path(
                &line,
                &at(2.0, b.origin + pt(60.0, 50.0)),
                &width_of(2.0),
                atrament_base::BLACK,
            );
            let dashed = StrokeStyle {
                dashes: vec![5.0, 5.0],
                ..width_of(2.0)
            };
            w.stroke_path(
                &line,
                &at(1.0, b.origin + pt(10.0, 80.0)),
                &dashed,
                atrament_base::BLACK,
            );
        })),
        ..Default::default()
    });
    let px = |x, y| h.tw.pixel(x, y);
    assert!(dark(px(15, 15)) && dark(px(29, 29)));
    assert!(white(px(31, 15)));
    assert!(dark(px(100, 49)) && dark(px(100, 51)) && dark(px(179, 50)));
    assert!(white(px(100, 53)) && white(px(100, 46)) && white(px(182, 50)));
    assert!(dark(px(12, 80)) && white(px(17, 80)) && dark(px(22, 80)));
    // Paths in the scene: one per call.
    assert_eq!(paths(&h).len(), 3);
}

#[test]
fn scaled_and_masked() {
    let h = open(2.0, || Painting {
        paint: Some(Arc::new(|b: Rect, w: &mut Window| {
            let mut square = VectorPath::new();
            square.add_rect(Rect::from_xywh(0.0, 0.0, 40.0, 40.0), 0.0, 0.0);
            // Cut to the left half by a content mask.
            w.push_content_mask(Rect::from_xywh(b.left(), b.top(), 30.0, 100.0));
            w.fill_path(&square, &at(1.0, b.origin + pt(10.0, 10.0)), rgb(0x1864ab));
            w.pop_content_mask();
        })),
        ..Default::default()
    });
    // Device pixels: the square from 20 to 100, cut at 60.
    let inside = h.tw.pixel(40, 40);
    assert!(inside.b > 150 && inside.r < 60, "{inside:?}");
    assert!(white(h.tw.pixel(70, 40)));
    assert!(white(h.tw.pixel(15, 40)));
}

#[test]
fn icon_fitted_and_reused() {
    let icon = VectorIcon::parse_svg(
        "<svg viewBox='0 0 24 24' fill='none' stroke='#000' stroke-width='2' \
         stroke-linecap='round'><path d='M4 12h16'/><circle cx='12' cy='5' r='1.5' \
         fill='#000'/></svg>",
    )
    .expect("an icon");
    let painted = icon.clone();
    let mut h = open(1.0, move || Painting {
        // A 48 × 30 box: the icon in its middle square of 30 (at 9 … 39 in x).
        paint: Some(Arc::new(move |b: Rect, w: &mut Window| {
            w.paint_icon(
                &painted,
                Rect::from_xywh(b.left() + 20.0, b.top() + 20.0, 48.0, 30.0),
                rgb(0xc92a2a),
            )
        })),
        ..Default::default()
    });
    let red = |p: Pixel| p.r > 150 && p.g < 90 && p.b < 90;
    let px = |h: &H, x, y| h.tw.pixel(x, y);
    // The line across the middle (× 1.25): from 29 + 5 to 29 + 25 at y 20 + 15, 2.5 px wide,
    // round.
    assert!(red(px(&h, 44, 35)) && red(px(&h, 52, 35)));
    assert!(white(px(&h, 44, 39)) && white(px(&h, 30, 35)) && white(px(&h, 57, 35)));
    // The dot above it (filled and stroked).
    assert!(red(px(&h, 44, 26)));
    // A second frame copies the same outline: the same primitives, in place.
    let first = paths(&h);
    assert_eq!(first.len(), 2); // what is filled, what is stroked
    let cached = icon.outline(30.0);
    assert_eq!(first[1].points.len(), cached.stroke.points.len());
    assert_eq!(first[1].points[0], cached.stroke.points[0] + pt(29.0, 20.0));
    h.view.update(&mut h.app, |_, cx| cx.notify());
    h.tw.settle(&mut h.app);
    assert!(Arc::ptr_eq(&icon.outline(30.0), &cached));
}

#[test]
fn superscript_and_overline() {
    // "2" a superscript, "ab" overlined (UTF-16 1..2 and 6..8; "√" is 3 bytes).
    let t = "x2 + √ab";
    let ab = t.find("ab").expect("ab");
    let h = open(1.0, || Painting {
        text: t.into(),
        spans: vec![
            (
                TextRange::new(1, 2),
                TextStyleRefinement {
                    font_size: Some(14.0),
                    baseline_shift: Some(8.0),
                    ..Default::default()
                },
            ),
            (
                TextRange::new(ab, ab + 2),
                TextStyleRefinement {
                    overline: Some(true),
                    ..Default::default()
                },
            ),
        ],
        ..Default::default()
    });
    let handle = h.view.read(&h.app).layout.clone();
    let l = handle.layout().expect("a layout");
    let line = l.lines()[0];
    let (mut y0, mut y1) = (0.0, 0.0);
    for g in l.glyphs() {
        if g.cluster == 0 {
            y0 = g.position.y;
        }
        if g.cluster == 1 {
            y1 = g.position.y;
        }
    }
    assert_eq!(y0, line.baseline);
    assert!((y1 - (line.baseline - 8.0)).abs() < 1e-3, "{y1}");
    // The overline: a quad over "ab" at the font's ascent above the baseline, as wide as the run.
    let bounds = handle.bounds();
    let x6 = bounds.left() + l.caret_x(ab, atrament_text::CaretAffinity::Downstream);
    let x8 = bounds.left() + l.caret_x(ab + 2, atrament_text::CaretAffinity::Downstream);
    let mut found = false;
    for p in h.app.window(h.tw.id).unwrap().scene().primitives() {
        let Primitive::Quad(q) = p else { continue };
        if (q.bounds.left() - x6).abs() > 0.5 || (q.bounds.right() - x8).abs() > 0.5 {
            continue;
        }
        found = q.bounds.bottom() < bounds.top() + line.baseline - 10.0 && q.bounds.height() >= 1.0;
    }
    assert!(found);
}
