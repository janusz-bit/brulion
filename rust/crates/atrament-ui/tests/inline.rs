//! tst_atrament_inline's cases in Rust (`tests/atrament/ui/tst_atrament_inline.cpp`; text offsets
//! in UTF-8 bytes): inline boxes in text — background shapes under a span's glyphs (a pill or a
//! rounded box around the glyphs: the fonts' ascent and descent, not the line box), one per line
//! when a span wraps, adjacent spans with equal backgrounds one shape, padding, inset and the
//! line's extent, drawn under the glyphs and (with paint_text's layers apart) under a selection —
//! and inline objects: the room the line reserves, the painter called with the object's bounds in
//! window coordinates, em sizes, wrapping as one unit, a link's hit region over it; a paragraph
//! clamped to some lines ending with "…", and glyphs drawn again after the atlas dropped them.
//! Shapes are checked in the scene against the paragraph's own layout, and in pixels (a pill's
//! corner is the page's, a square box's is the shape's). Polish text throughout.

mod common;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use atrament_base::{BLACK, Color, Corners, Edges, Size, TRANSPARENT, TextRange, WHITE, pt, rgb};
use atrament_scene::{Background, Primitive, Quad};
use atrament_text::{
    CaretAffinity, FaceId, FontCollection, FontRun, FontStyle, FontWeight, InlineBox,
    ParagraphStyle, TextLayout,
};
use atrament_ui::testplatform::{TestPlatform, TestWindow};
use atrament_ui::*;

/// Inter's regular and bold faces, Inter the fallback, as the C++ test loads them.
fn fonts() -> FontCollection {
    let dir = common::font_dir();
    let mut f = FontCollection::new();
    for file in ["ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf"] {
        assert_eq!(f.add_font_file(dir.join(file)).len(), 1, "{file}");
    }
    f.set_fallback_families(&["Brulion Inter"]);
    f
}

/// The paragraph's top-left in the window.
const PAD: f32 = 10.0;
const SIZE: f32 = 16.0;
const LINE: f32 = 28.0;

const PILL: Color = rgb(0xd9480f);
const MARK: Color = rgb(0xffd43b);

/// A paragraph with spans, `width` wide, in Inter 16 on lines of 28 px.
struct Para {
    text: String,
    spans: Vec<TextSpan>,
    width: f32,
    size: f32,
    links: Vec<TextRange>,
    clicks: u32,
    max_lines: usize,
    handle: TextLayoutHandle,
}

impl Render for Para {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut t = text(self.text.clone())
            .spans(self.spans.iter().cloned())
            .max_lines(self.max_lines)
            .track_layout(&self.handle);
        for &range in &self.links {
            let this = cx.weak_entity();
            t = t.link(range, move |_, _, app| {
                this.update(app, |p, c| {
                    p.clicks += 1;
                    c.notify();
                });
            });
        }
        div().size_full().bg(WHITE).p(PAD).child(
            div()
                .w(self.width)
                .text_size(self.size)
                .line_height(LINE)
                .text_color(BLACK)
                .font_family("Brulion Inter")
                .child(t),
        )
    }
}

struct H {
    _platform: Rc<TestPlatform>,
    app: App,
    tw: TestWindow,
    para: Entity<Para>,
}

impl H {
    fn new(text: &str, spans: Vec<TextSpan>) -> H {
        H::with_width(text, spans, 420.0)
    }
    fn with_width(text: &str, spans: Vec<TextSpan>, width: f32) -> H {
        let platform = TestPlatform::new();
        let mut app = App::new(platform.clone(), fonts());
        let para = app.new_entity(|_| Para {
            text: text.to_string(),
            spans,
            width,
            size: SIZE,
            links: Vec::new(),
            clicks: 0,
            max_lines: 0,
            handle: TextLayoutHandle::new(),
        });
        let tw = platform.open_window(
            &mut app,
            Size {
                width: 460.0,
                height: 200.0,
            },
            1.0,
            para.view(),
        );
        H {
            _platform: platform,
            app,
            tw,
            para,
        }
    }
    fn change(&mut self, f: impl FnOnce(&mut Para)) {
        self.para.update(&mut self.app, |p, cx| {
            f(p);
            cx.notify();
        });
        self.tw.settle(&mut self.app);
    }
    fn primitives(&self) -> &[Primitive] {
        self.app
            .window(self.tw.id)
            .expect("the window")
            .scene()
            .primitives()
    }
    fn quads(&self, c: Color) -> Vec<Quad> {
        quads_of(self.primitives(), c)
    }
    fn index_of(&self, c: Color) -> usize {
        let all = self.primitives();
        all.iter()
            .position(|p| matches!(p, Primitive::Quad(q) if q.background.color == c))
            .unwrap_or(all.len())
    }
    fn first_glyph(&self) -> usize {
        let all = self.primitives();
        all.iter()
            .position(|p| matches!(p, Primitive::MonochromeSprite(_)))
            .unwrap_or(all.len())
    }
    fn inter(&self) -> FaceId {
        self.app.text_system().borrow().fonts().match_family(
            "Brulion Inter",
            FontWeight::NORMAL,
            FontStyle::Normal,
        )
    }
    /// The paragraph's layout as Text makes it: the text cut at `cuts` into runs of Inter Regular
    /// (one style per piece), `boxes` the pieces laid out as inline boxes.
    fn layout(
        &self,
        text: &str,
        mut cuts: Vec<usize>,
        width: f32,
        boxes: &[(usize, InlineBox)],
    ) -> Arc<TextLayout> {
        cuts.push(0);
        cuts.push(text.len());
        cuts.sort_unstable();
        cuts.dedup();
        let face = self.inter();
        let runs: Vec<FontRun> = cuts
            .windows(2)
            .enumerate()
            .map(|(i, w)| FontRun {
                length: w[1] - w[0],
                face,
                font_size: SIZE,
                style_index: i as u32,
                inline_box: boxes.iter().find(|b| b.0 == w[0]).map(|b| b.1),
                ..Default::default()
            })
            .collect();
        self.app.text_system().borrow_mut().layout(
            text,
            &runs,
            &ParagraphStyle {
                wrap_width: Some(width),
                line_height: LINE,
                ..Default::default()
            },
        )
    }
}

fn quads_of(all: &[Primitive], c: Color) -> Vec<Quad> {
    all.iter()
        .filter_map(|p| match p {
            Primitive::Quad(q) if q.background.color == c => Some(*q),
            _ => None,
        })
        .collect()
}

fn background(range: TextRange, b: TextBackground) -> TextSpan {
    TextSpan {
        range,
        style: TextStyleRefinement {
            background: Some(Some(b)),
            ..Default::default()
        },
        object: None,
    }
}

fn pill(color: Color, group: u32) -> TextBackground {
    TextBackground {
        color,
        pill: true,
        group,
        ..Default::default()
    }
}

fn range_of(text: &str, piece: &str) -> TextRange {
    let at = text.find(piece).expect("in the text");
    TextRange::new(at, at + piece.len())
}

fn near(a: f32, b: f32, tolerance: f32) -> bool {
    (a - b).abs() <= tolerance
}

fn near1(a: f32, b: f32) -> bool {
    near(a, b, 1.01)
}

thread_local! {
    /// What inline object painters were told, in order (each test runs on its own thread).
    static PAINTED: RefCell<Vec<InlineObjectPaint>> = const { RefCell::new(Vec::new()) };
}

fn painted() -> Vec<InlineObjectPaint> {
    PAINTED.with(|p| p.borrow().clone())
}

fn last_painted() -> InlineObjectPaint {
    *painted().last().expect("an object painted")
}

fn clear_painted() {
    PAINTED.with(|p| p.borrow_mut().clear());
}

/// An inline object's painter (`text::InlineObjectPainter`).
type Painter = Rc<dyn Fn(&InlineObjectPaint, &mut Window, &mut App)>;

fn recorder(c: Color) -> Painter {
    Rc::new(move |p: &InlineObjectPaint, w: &mut Window, _: &mut App| {
        PAINTED.with(|v| v.borrow_mut().push(*p));
        w.paint_quad(
            p.bounds,
            Some(Background::solid(c)),
            Edges::default(),
            TRANSPARENT,
            Corners::default(),
        );
    })
}

fn object(range: TextRange, size: InlineObjectSize, c: Color) -> TextSpan {
    TextSpan {
        range,
        style: TextStyleRefinement::default(),
        object: Some(InlineObject {
            size,
            paint: Some(recorder(c)),
            ..Default::default()
        }),
    }
}

fn size(width: f32, ascent: f32, descent: f32) -> InlineObjectSize {
    InlineObjectSize {
        width,
        ascent,
        descent,
        em: false,
    }
}

#[test]
fn pill_around_glyphs() {
    let t = "Spotkanie #zespół jutro o 9";
    let tag = range_of(t, "#zespół");
    let h = H::new(t, vec![background(tag, pill(PILL, 0))]);
    let q = h.quads(PILL);
    assert_eq!(q.len(), 1);
    let l = h.layout(t, vec![tag.start, tag.end], 420.0, &[]);
    let m = h.app.text_system().borrow().fonts().metrics(h.inter());
    let baseline = PAD + l.lines()[0].baseline;
    let r = q[0].bounds;
    assert!(near1(
        r.left(),
        PAD + l.caret_x(tag.start, CaretAffinity::Downstream)
    ));
    assert!(near1(
        r.right(),
        PAD + l.caret_x(tag.end, CaretAffinity::Downstream)
    ));
    assert!(near1(r.top(), baseline - m.ascent * SIZE));
    assert!(near1(r.bottom(), baseline + m.descent * SIZE));
    assert!(r.height() < LINE - 5.0); // the glyphs' extent, not the line box
    assert!(near(q[0].corner_radii.top_left, r.height() / 2.0, 0.01));
    assert!(near(q[0].corner_radii.bottom_right, r.height() / 2.0, 0.01));
    // Drawn under the glyphs.
    assert!(h.index_of(PILL) < h.first_glyph());
}

#[test]
fn pill_across_lines() {
    // A chip with spaces inside wraps: one whole pill per line it shows on.
    let t = "Zebranie: \u{a0}spotkanie z całym zespołem projektowym w czwartek\u{a0} i potem.";
    let chip = range_of(
        t,
        "\u{a0}spotkanie z całym zespołem projektowym w czwartek\u{a0}",
    );
    let h = H::with_width(t, vec![background(chip, pill(PILL, 0))], 150.0);
    let q = h.quads(PILL);
    let l = h.layout(t, vec![chip.start, chip.end], 150.0, &[]);
    let pieces = l.glyph_rects(chip);
    assert!(pieces.len() >= 2);
    assert_eq!(q.len(), pieces.len());
    for (q, piece) in q.iter().zip(&pieces) {
        assert!(near1(q.bounds.left(), PAD + piece.rect.left()));
        assert!(near1(q.bounds.right(), PAD + piece.rect.right()));
        assert!(near1(q.bounds.top(), PAD + piece.rect.top()));
        // Each a whole pill.
        assert!(near(q.corner_radii.top_left, q.bounds.height() / 2.0, 0.01));
    }
    assert!(near1(q[1].bounds.left(), PAD));
    assert!(near1(
        q[0].bounds.right(),
        PAD + l.lines()[pieces[0].line].width
    ));
    assert!(q[1].bounds.top() > q[0].bounds.bottom());
}

#[test]
fn adjacent_spans_one_shape() {
    // A highlight with a bold word inside: three pieces of text, one shape.
    let t = "To ważne zdanie z pogrubieniem w środku.";
    let mark = range_of(t, "ważne zdanie z pogrubieniem w środku");
    let b = TextBackground {
        color: MARK,
        radius: 4.0,
        ..Default::default()
    };
    let bold = TextSpan {
        range: range_of(t, "pogrubieniem"),
        style: TextStyleRefinement {
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        },
        object: None,
    };
    let mut h = H::new(t, vec![background(mark, b), bold]);
    assert_eq!(h.quads(MARK).len(), 1);
    assert!(h.quads(MARK)[0].bounds.width() > 200.0);

    // Two tags side by side with one look: two shapes when their groups differ, one when equal.
    let tags = "Tagi: #jeden#dwa i reszta";
    let one = range_of(tags, "#jeden");
    let two = range_of(tags, "#dwa");
    h.change(|p| {
        p.text = tags.into();
        p.spans = vec![
            background(one, pill(PILL, 1)),
            background(two, pill(PILL, 2)),
        ];
    });
    assert_eq!(h.quads(PILL).len(), 2);
    h.change(|p| {
        p.spans = vec![
            background(one, pill(PILL, 7)),
            background(two, pill(PILL, 7)),
        ]
    });
    assert_eq!(h.quads(PILL).len(), 1);
    // Equal groups but another look (a colour): two shapes.
    h.change(|p| {
        p.spans = vec![
            background(one, pill(PILL, 7)),
            background(two, pill(MARK, 7)),
        ]
    });
    assert_eq!(h.quads(PILL).len(), 1);
    assert_eq!(h.quads(MARK).len(), 1);
    // A transparent background draws nothing.
    h.change(|p| p.spans = vec![background(one, pill(TRANSPARENT, 0))]);
    assert!(h.quads(TRANSPARENT).is_empty());
    assert!(h.quads(PILL).is_empty());
}

#[test]
fn padding_inset_and_extent() {
    let t = "Kod fn(źdźbło) w zdaniu";
    let code = range_of(t, "fn(źdźbło)");
    let mut h = H::new(t, vec![background(code, pill(PILL, 0))]);
    let plain = h.quads(PILL)[0].bounds;
    let padded = TextBackground {
        padding_x: 3.0,
        ..pill(PILL, 0)
    };
    h.change(|p| p.spans = vec![background(code, padded)]);
    let wide = h.quads(PILL)[0].bounds;
    assert!(near1(wide.left(), plain.left() - 3.0));
    assert!(near1(wide.right(), plain.right() + 3.0));
    assert!(near1(wide.height(), plain.height()));
    // The line's layout is the same: padding reserves no room.
    let mut inset = TextBackground {
        inset: 2.0,
        ..pill(PILL, 0)
    };
    h.change(|p| p.spans = vec![background(code, inset)]);
    let thin = h.quads(PILL)[0].bounds;
    assert!(near1(thin.height(), plain.height() - 4.0));
    assert!(near1(thin.left(), plain.left()));
    inset.inset = -3.0;
    h.change(|p| p.spans = vec![background(code, inset)]);
    assert!(near1(
        h.quads(PILL)[0].bounds.height(),
        plain.height() + 6.0
    ));
    // The line's extent: as tall as the line box (28 px).
    let line = TextBackground {
        extent: TextBackgroundExtent::Line,
        ..pill(PILL, 0)
    };
    h.change(|p| p.spans = vec![background(code, line)]);
    let tall = h.quads(PILL)[0].bounds;
    assert!(near1(tall.height(), LINE));
    assert!(near1(tall.top(), PAD));
    // An inset larger than the glyphs: a 1 px line, never upside down.
    inset.inset = 40.0;
    h.change(|p| p.spans = vec![background(code, inset)]);
    assert_eq!(h.quads(PILL).len(), 1);
    assert!(h.quads(PILL)[0].bounds.height() <= 1.01);
}

#[test]
fn box_corners() {
    let t = "Zwykły `kod` i ==zakreślenie==";
    let mut b = TextBackground {
        color: MARK,
        radius: 4.0,
        ..Default::default()
    };
    let mut h = H::new(t, vec![background(range_of(t, "`kod`"), b)]);
    let q = h.quads(MARK)[0];
    assert_eq!(q.corner_radii.top_left, 4.0);
    assert_eq!(q.corner_radii.bottom_left, 4.0);
    // A radius larger than the shape is clamped to half its height (a pill).
    b.radius = 100.0;
    h.change(|p| p.spans = vec![background(range_of(t, "`kod`"), b)]);
    let big = h.quads(MARK)[0];
    assert!(near(
        big.corner_radii.top_left,
        big.bounds.height() / 2.0,
        0.01
    ));
}

#[test]
fn pixels_of_a_pill() {
    // A pill over six no-break spaces (no ink of its own), opaque on white: its middle is the
    // pill's colour, the corner of its bounding box is the page's; a square box fills its corner.
    let t = "ą\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}ę";
    let room = TextRange::new("ą".len(), t.len() - "ę".len()); // (UTF-16 1..7)
    let mut h = H::new(t, vec![background(room, pill(PILL, 0))]);
    let r = h.quads(PILL)[0].bounds;
    let middle = h.tw.pixel(
        (r.left() + r.width() / 2.0) as i32,
        (r.top() + r.height() / 2.0) as i32,
    );
    assert!(
        middle.r > 200 && middle.g < 110 && middle.b < 40,
        "{middle:?}"
    );
    let corner = h.tw.pixel(r.left() as i32, r.top() as i32);
    assert!(corner.g > 230 && corner.b > 230, "{corner:?}");
    // The middle of its left end is inside the round end.
    let end =
        h.tw.pixel(r.left() as i32 + 1, (r.top() + r.height() / 2.0) as i32);
    assert!(end.r > 200 && end.g < 160, "{end:?}");
    let square = TextBackground {
        color: PILL,
        ..Default::default()
    };
    h.change(|p| p.spans = vec![background(room, square)]);
    let s = h.quads(PILL)[0].bounds;
    let filled = h.tw.pixel(s.left() as i32, s.top() as i32);
    assert!(filled.r > 200 && filled.g < 110, "{filled:?}");
}

/// paint_text's layers apart: the shapes, a selection over them, the glyphs over both.
struct Layers;

impl Render for Layers {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(WHITE).child(
            canvas(|bounds, w, app| {
                let t = "Zaznacz ważny fragment";
                let l = {
                    let mut system = app.text_system().borrow_mut();
                    let face = system.fonts().match_family(
                        "Brulion Inter",
                        FontWeight::NORMAL,
                        FontStyle::Normal,
                    );
                    let runs = [FontRun {
                        length: t.len(),
                        face,
                        font_size: SIZE,
                        ..Default::default()
                    }];
                    system.layout(t, &runs, &ParagraphStyle::default())
                };
                let styles = [TextPaintStyle {
                    color: BLACK,
                    background: Some(TextBackground {
                        color: MARK,
                        radius: 3.0,
                        ..Default::default()
                    }),
                    ..Default::default()
                }];
                w.paint_text_backgrounds(&l, bounds.origin, &styles);
                for s in l.selection_rects(TextRange::new(0, "Zaznacz".len())) {
                    w.paint_quad(
                        s.translated(bounds.origin),
                        Some(Background::solid(PILL)),
                        Edges::default(),
                        TRANSPARENT,
                        Corners::default(),
                    );
                }
                w.paint_text_glyphs(&l, bounds.origin, &styles, app);
            })
            .w(300.0)
            .h(40.0),
        )
    }
}

#[test]
fn layers_under_a_selection() {
    let platform = TestPlatform::new();
    let mut app = App::new(platform.clone(), fonts());
    let view = app.new_entity(|_| Layers);
    let tw = platform.open_window(
        &mut app,
        Size {
            width: 320.0,
            height: 60.0,
        },
        1.0,
        view.view(),
    );
    let all = app.window(tw.id).unwrap().scene().primitives();
    let shape = all
        .iter()
        .position(|p| matches!(p, Primitive::Quad(q) if q.background.color == MARK))
        .unwrap_or(all.len());
    let selection = all
        .iter()
        .position(|p| matches!(p, Primitive::Quad(q) if q.background.color == PILL))
        .unwrap_or(all.len());
    let glyph = all
        .iter()
        .position(|p| matches!(p, Primitive::MonochromeSprite(_)))
        .unwrap_or(all.len());
    assert!(shape < selection);
    assert!(selection < glyph);
    assert!(glyph < all.len());
}

#[test]
fn inline_object_painted() {
    // A checkbox at U+FFFC: 18 px wide, 14 above the baseline, 4 below.
    let t = "Zadanie \u{fffc} gotowe na jutro";
    let at = range_of(t, "\u{fffc}"); // (UTF-16 8..9)
    let ink = rgb(0x2f9e44);
    let mut h = H::new(t, vec![object(at, size(18.0, 14.0, 4.0), ink)]);
    assert!(!painted().is_empty());
    let p = last_painted();
    assert_eq!(p.range, at);
    assert!(near(p.bounds.width(), 18.0, 0.01));
    assert!(near(p.bounds.height(), 18.0, 0.01));
    assert!(near(p.bounds.top(), p.baseline - 14.0, 0.01));
    assert_eq!(p.color, BLACK);
    assert_eq!(p.font_size, SIZE);
    let l = h.layout(
        t,
        vec![at.start, at.end],
        420.0,
        &[(
            at.start,
            InlineBox {
                width: 18.0,
                ascent: 14.0,
                descent: 4.0,
            },
        )],
    );
    let caret = |o| l.caret_x(o, CaretAffinity::Downstream);
    assert!(near(p.bounds.left(), PAD + caret(at.start), 0.01));
    assert!(near(p.baseline, PAD + l.lines()[0].baseline, 0.01));
    assert!(near(caret(at.end) - caret(at.start), 18.0, 0.01)); // the room reserved
    // The painter's quad is drawn after the text (over its shapes and glyphs).
    assert!(h.index_of(ink) > h.first_glyph());
    assert_eq!(h.quads(ink).len(), 1);
    // An object without a painter keeps its room and draws nothing.
    clear_painted();
    h.change(|p| {
        p.spans = vec![TextSpan {
            range: at,
            style: TextStyleRefinement::default(),
            object: Some(InlineObject {
                size: size(18.0, 14.0, 4.0),
                paint: None,
                ..Default::default()
            }),
        }]
    });
    assert!(painted().is_empty());
    assert!(h.quads(ink).is_empty());
}

#[test]
fn inline_object_in_ems() {
    // An icon sized in ems grows with a heading's text.
    let t = "Nagłówek \u{fffc} ze znaczkiem";
    let at = range_of(t, "\u{fffc}"); // (UTF-16 9..10)
    let mut h = H::new(
        t,
        vec![object(
            at,
            InlineObjectSize {
                width: 1.0,
                ascent: 0.75,
                descent: 0.25,
                em: true,
            },
            rgb(0x1971c2),
        )],
    );
    assert!(near(last_painted().bounds.width(), SIZE, 0.01));
    h.change(|p| p.size = 32.0);
    let big = last_painted();
    assert!(near(big.bounds.width(), 32.0, 0.01));
    assert!(near(big.bounds.height(), 32.0, 0.01));
    assert!(near(big.bounds.bottom(), big.baseline + 8.0, 0.01));
    assert_eq!(big.font_size, 32.0);
}

#[test]
fn inline_object_wraps_as_one_unit() {
    // A page icon over three no-break spaces, glued by a fourth to the link's text: at a narrow
    // width it goes to the next line with the word, whole.
    let t = "Przeczytaj koniecznie \u{a0}\u{a0}\u{a0}\u{a0}Źródła";
    let at = t.find('\u{a0}').unwrap();
    let mut h = H::new(
        t,
        vec![object(
            TextRange::new(at, at + 3 * "\u{a0}".len()),
            size(14.0, 12.0, 3.0),
            rgb(0x1971c2),
        )],
    );
    let first_line = last_painted().baseline;
    for width in [200.0, 150.0, 110.0] {
        h.change(|p| p.width = width);
        let p = last_painted();
        assert!(near(p.bounds.width(), 14.0, 0.01));
        if width <= 150.0 {
            assert!(p.baseline > first_line, "{width}");
            assert!(near(p.bounds.left(), PAD, 0.01)); // starts its line
        }
    }
}

#[test]
fn spans_around_an_object() {
    // A span that ends inside an object does not cut it (one run, one painter call, its whole
    // width); of two objects that overlap the first wins; a span over the whole object styles it.
    let t = "Strona \u{a0}\u{a0}\u{a0}\u{a0}Dom";
    let nbsp = "\u{a0}".len();
    let start = "Strona ".len();
    // (UTF-16 7..10, 8..14 and 9..12.)
    let first = TextRange::new(start, start + 3 * nbsp);
    let second = TextRange::new(start + 2 * nbsp, range_of(t, "D").end);
    let blue = rgb(0x1c7ed6);
    let mut link = TextSpan {
        range: TextRange::new(start + nbsp, t.len()),
        style: TextStyleRefinement {
            color: Some(blue),
            ..Default::default()
        },
        object: None,
    };
    let green = rgb(0x2f9e44);
    let red = rgb(0xe03131);
    let mut h = H::new(
        t,
        vec![
            object(first, size(15.0, 11.0, 2.0), green),
            link.clone(),
            object(second, size(40.0, 11.0, 2.0), red),
        ],
    );
    for p in painted() {
        assert_eq!(p.range.start, start); // the second object, overlapping the first, is never drawn
    }
    assert_eq!(h.quads(red).len(), 0);
    assert_eq!(h.quads(green).len(), 1);
    assert!(near(last_painted().bounds.width(), 15.0, 0.01));
    assert_eq!(last_painted().color, BLACK); // the link's colour starts inside it
    link.range = TextRange::new(start, t.len());
    h.change(|p| p.spans = vec![object(first, size(15.0, 11.0, 2.0), green), link]);
    assert_eq!(last_painted().color, blue);
}

#[test]
fn link_over_an_object() {
    // A link over an icon and its word: a click on the icon is the link's (its hit region covers
    // the object's room).
    let t = "Idź do \u{a0}\u{a0}\u{a0}\u{a0}Głównej";
    let start = "Idź do ".len();
    let icon = TextRange::new(start, start + 3 * "\u{a0}".len()); // (UTF-16 7..10)
    let mut h = H::new(t, vec![object(icon, size(16.0, 12.0, 3.0), rgb(0x2f9e44))]);
    h.change(|p| p.links.push(TextRange::new(start, t.len())));
    let p = last_painted();
    h.tw.simulate_click(
        &mut h.app,
        pt(
            p.bounds.left() + p.bounds.width() / 2.0,
            p.bounds.top() + p.bounds.height() / 2.0,
        ),
    );
    assert_eq!(h.para.read(&h.app).clicks, 1);
    h.tw.simulate_mouse_move(
        &mut h.app,
        pt(p.bounds.left() + 3.0, p.bounds.top() + 3.0),
        None,
    );
    assert_eq!(h.tw.cursor(), CursorStyle::PointingHand);
}

#[test]
fn max_lines_ends_with_an_ellipsis() {
    // A query result's text (QueryBlockView's BRichText, maximumLineCount 4): at most N lines,
    // the last ending with "…" where its text would go on, inside the width.
    let t = "Zażółć gęślą jaźń, a potem pojechać do Łodzi po świeże pączki z różą, \
             kupić źdźbła trawy dla żółwia i wrócić przez Gdańsk, Kraków oraz Wrocław.";
    let mut h = H::with_width(t, Vec::new(), 160.0);
    let handle = h.para.read(&h.app).handle.clone();
    assert!(handle.layout().unwrap().lines().len() > 3);
    assert_eq!(handle.layout().unwrap().text(), t); // no limit: the whole text
    h.change(|p| p.max_lines = 3);
    let shown = handle.layout().expect("a layout");
    // (The layout keeps the whole text — screen readers read it —; its lines show the start, the
    // last one ending with the ellipsis glyph: TextLayout's truncation, ParagraphStyle::max_lines.)
    assert_eq!(shown.lines().len(), 3);
    assert!(shown.truncated());
    assert_eq!(shown.text(), t);
    // Within the width, three lines tall; the last line holds at most what the third line of the
    // whole text does (shortened for the ellipsis), no space before the ellipsis.
    let last = shown.lines().last().unwrap();
    assert!(last.width <= 160.01, "{}", last.width);
    assert!(near(shown.size().height, 3.0 * LINE, 0.01));
    let full = h.layout(t, Vec::new(), 160.0, &[]);
    let third = &full.lines()[2];
    assert!(last.end <= third.end);
    assert_ne!(t.as_bytes()[last.end - 1], b' ');
    // A text of fewer lines than the limit is left as it is.
    h.change(|p| p.max_lines = 30);
    assert!(!handle.layout().unwrap().truncated());
    assert_eq!(handle.layout().unwrap().lines().len(), full.lines().len());
    h.change(|p| {
        p.text = "Krótki tekst".into();
        p.max_lines = 1;
    });
    assert!(!handle.layout().unwrap().truncated());
}

/// A paragraph drawn again draws its glyphs from the tiles it found last time (TextLayout's paint
/// cache) — unless the atlas dropped tiles since: then they are found (rasterized) again, and the
/// frame is the same as before.
#[test]
fn glyphs_drawn_again_after_the_atlas_dropped_them() {
    let mut h = H::new("Zażółć gęślą jaźń — ąćęłńóśźż", Vec::new());
    let before = h.tw.image().pixels;
    h.tw.draw(&mut h.app);
    assert!(h.tw.image().pixels == before);
    h.app.atlas_mut().begin_frame();
    h.app.atlas_mut().collect_garbage(0); // every tile goes, its page cleared
    assert_eq!(h.app.atlas().tile_count(), 0);
    h.tw.draw(&mut h.app);
    assert!(h.app.atlas().tile_count() > 0);
    assert!(h.tw.image().pixels == before);
}
