//! tst_atrament_align's cases in Rust (`tests/atrament/ui/tst_atrament_align.cpp`; text offsets
//! in UTF-8 bytes): text aligned right or centred — everything the paragraph gives is where its
//! glyphs are drawn: a link's hit region and its node for screen readers, the offsets of a
//! TextLayoutHandle, an inline object's box, a text field's caret — in a wrapping text, a text
//! that does not wrap in a wider box, and a TextInput; a clamped paragraph ending with "…", and
//! one that does not wrap cut at its box.

mod common;

use std::cell::Cell;
use std::rc::Rc;

use atrament_base::{BLACK, Rect, Size, TextRange, WHITE, pt};
use atrament_text::{CaretAffinity, FontCollection, TextAlign};
use atrament_ui::testplatform::{TestPlatform, TestWindow};
use atrament_ui::textinput::{TextInput, TextInputOptions};
use atrament_ui::*;

/// Inter's regular face, its own fallback, as the C++ test loads it.
fn fonts() -> FontCollection {
    let mut f = FontCollection::new();
    assert_eq!(
        f.add_font_file(common::font_dir().join("ui/BrulionInter-Regular.ttf"))
            .len(),
        1
    );
    f.set_fallback_families(&["Brulion Inter"]);
    f
}

/// "Idź do Głównej" and two no-break spaces an object stands on; the link is "Głównej".
const TEXT: &str = "Idź do Głównej\u{a0}\u{a0}";
const LINK: TextRange = TextRange::new(8, 17);
const OBJECT: TextRange = TextRange::new(17, 21);
const OBJECT_WIDTH: f32 = 20.0;
const ROW_LEFT: f32 = 10.0;
const ROW_WIDTH: f32 = 400.0;

struct Para {
    align: TextAlign,
    nowrap: bool,
    width: f32,
    link: u32,
    row: u32,
    /// What the object's painter was told.
    object: Rc<Cell<Rect>>,
    handle: TextLayoutHandle,
}

impl Default for Para {
    fn default() -> Self {
        Para {
            align: TextAlign::Right,
            nowrap: false,
            width: ROW_WIDTH,
            link: 0,
            row: 0,
            object: Rc::new(Cell::new(Rect::default())),
            handle: TextLayoutHandle::new(),
        }
    }
}

impl Render for Para {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bump = |field: fn(&mut Para) -> &mut u32| {
            let this = cx.weak_entity();
            move |_: &ClickEvent, _: &mut Window, app: &mut App| {
                this.update(app, |p, c| {
                    *field(p) += 1;
                    c.notify();
                });
            }
        };
        let object = self.object.clone();
        // (A column: the text as wide as the row, as a block's text is.)
        let mut row = div()
            .id("row")
            .flex_col()
            .w(self.width)
            .text_size(16.0)
            .text_color(BLACK)
            .font_family("Brulion Inter")
            .on_click(bump(|p| &mut p.row));
        if self.align == TextAlign::Right {
            row = row.text_right();
        } else if self.align == TextAlign::Center {
            row = row.text_center();
        }
        if self.nowrap {
            row = row.whitespace_nowrap();
        }
        div().size_full().bg(WHITE).p(ROW_LEFT).child(
            row.child(
                text(TEXT)
                    .link(LINK, bump(|p| &mut p.link))
                    .inline_object(
                        OBJECT,
                        InlineObjectSize {
                            width: OBJECT_WIDTH,
                            ascent: 12.0,
                            descent: 2.0,
                            em: false,
                        },
                        Some(Rc::new(
                            move |p: &InlineObjectPaint, _: &mut Window, _: &mut App| {
                                object.set(p.bounds)
                            },
                        )),
                    )
                    .track_layout(&self.handle),
            ),
        )
    }
}

struct Field {
    input: Entity<TextInput>,
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(WHITE).p(ROW_LEFT).child(
            div()
                .w(ROW_WIDTH)
                .text_size(16.0)
                .text_color(BLACK)
                .font_family("Brulion Inter")
                .text_right()
                .child(self.input.clone()),
        )
    }
}

fn link_node(tree: &AccessibilityTree) -> Option<&AccessibilityNode> {
    tree.nodes().iter().find(|n| n.role == Role::Link)
}

/// The columns with ink (dark pixels) between y0 and y1: (first, last), or (-1, -1).
fn ink_columns(tw: &TestWindow, y0: i32, y1: i32) -> (i32, i32) {
    let (mut first, mut last) = (-1, -1);
    for x in 0..500 {
        if (y0..y1).any(|y| tw.pixel(x, y).r < 140) {
            if first < 0 {
                first = x;
            }
            last = x;
        }
    }
    (first, last)
}

struct H {
    _platform: Rc<TestPlatform>,
    app: App,
    tw: TestWindow,
}

impl H {
    fn open<T: Render>(height: f32, make: impl FnOnce(&mut Context<T>) -> T) -> (H, Entity<T>) {
        let platform = TestPlatform::new();
        let mut app = App::new(platform.clone(), fonts());
        let view = app.new_entity(make);
        let tw = platform.open_window(
            &mut app,
            Size {
                width: 500.0,
                height,
            },
            1.0,
            view.view(),
        );
        (
            H {
                _platform: platform,
                app,
                tw,
            },
            view,
        )
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let r = self.app.update_window(self.tw.id, f).expect("the window");
        self.tw.settle(&mut self.app);
        r
    }
    fn window(&self) -> &Window {
        self.app.window(self.tw.id).expect("the window")
    }
}

#[test]
fn aligned() {
    let rows = [
        ("right", TextAlign::Right, false),
        ("centre", TextAlign::Center, false),
        ("right, no wrapping", TextAlign::Right, true),
        ("centre, no wrapping", TextAlign::Center, true),
    ];
    for (row, align, nowrap) in rows {
        let (mut h, para) = H::open(80.0, |_| Para {
            align,
            nowrap,
            ..Default::default()
        });
        h.with(|w, _| w.set_accessibility_enabled(true));

        // Where the glyphs are: the object's box right after them, at the row's right edge (or
        // the whole line in its middle).
        let object = para.read(&h.app).object.get();
        assert!(!object.is_empty(), "{row}");
        let (ink_left, ink_right) = ink_columns(&h.tw, 10, 40);
        assert!(ink_left >= 0, "{row}");
        assert!(
            (object.left() - ink_right as f32).abs() < 4.0,
            "{row}: object {}, ink to {ink_right}",
            object.left()
        );
        if align == TextAlign::Right {
            assert!(
                (object.right() - (ROW_LEFT + ROW_WIDTH)).abs() < 1.0,
                "{row}: {}",
                object.right()
            );
        } else {
            let middle = (ink_left as f32 + object.right()) / 2.0;
            assert!(
                (middle - (ROW_LEFT + ROW_WIDTH / 2.0)).abs() < 2.0,
                "{row}: {middle}"
            );
        }

        // The layout handle's offsets and carets are the drawn ones.
        let handle = para.read(&h.app).handle.clone();
        let layout = handle.layout().expect("a layout");
        let y = handle.bounds().center().y;
        assert_eq!(handle.offset_at(pt(ink_left as f32, y)), Some(0), "{row}");
        assert_eq!(
            handle.offset_at(pt(ink_right as f32 + 1.0, y)),
            Some(LINK.end),
            "{row}"
        );
        let caret0 =
            handle.bounds().left() + layout.caret_rect(0, CaretAffinity::Downstream).left();
        assert!(
            (caret0 - ink_left as f32).abs() < 3.0,
            "{row}: {caret0} vs {ink_left}"
        );
        let caret_object =
            handle.bounds().left() + layout.caret_x(OBJECT.start, CaretAffinity::Downstream);
        assert!(
            (caret_object - object.left()).abs() < 0.5,
            "{row}: {caret_object}"
        );

        // The link: its node over its glyphs, a click on its last letter runs it, not the row's
        // click.
        let link = link_node(h.window().accessibility_tree()).expect("a link node");
        assert!(
            (link.bounds.right() - object.left()).abs() < 0.5,
            "{row}: {} vs {}",
            link.bounds.right(),
            object.left()
        );
        h.tw.simulate_click(&mut h.app, pt(ink_right as f32 - 3.0, y));
        assert_eq!(para.read(&h.app).link, 1, "{row}");
        assert_eq!(para.read(&h.app).row, 0, "{row}");
        // Before the line's glyphs: the row's.
        h.tw.simulate_click(&mut h.app, pt(ink_left as f32 - 4.0, y));
        assert_eq!(para.read(&h.app).row, 1, "{row}");
        assert_eq!(para.read(&h.app).link, 1, "{row}");
    }
}

#[test]
fn wrapped_lines_each_aligned() {
    // Two lines ("Idź do" / "Głównej  "), each at the right edge of a narrow row.
    let (h, para) = H::open(100.0, |_| Para {
        width: 110.0,
        ..Default::default()
    });
    let handle = para.read(&h.app).handle.clone();
    let layout = handle.layout().expect("a layout");
    assert_eq!(layout.lines().len(), 2);
    let first = &layout.lines()[0];
    let second = &layout.lines()[1];
    let right = ROW_LEFT + 110.0;
    let top = handle.bounds().top();
    let (first_left, first_right) = ink_columns(
        &h.tw,
        (top + first.top) as i32,
        (top + first.top + first.height) as i32,
    );
    assert!((first_right as f32 - right).abs() < 3.0, "{first_right}");
    assert!(first_left > ROW_LEFT as i32 + 20);
    // The second line ends with the object at the edge.
    let object = para.read(&h.app).object.get();
    assert!((object.right() - right).abs() < 1.0, "{}", object.right());
    assert!(object.top() >= top + second.top - 0.5);
    // ↑ from before the object lands on the first line under the same x, where it is drawn.
    let x = layout.caret_x(OBJECT.start, CaretAffinity::Downstream);
    let above = layout.offset_above(OBJECT.start, x).expect("a line above");
    assert!(above < first.end);
    let above_x = handle.bounds().left() + layout.caret_x(above, CaretAffinity::Downstream);
    assert!(
        above_x >= first_left as f32 - 2.0 && above_x <= first_right as f32 + 2.0,
        "{above_x} in {first_left}…{first_right}"
    );
    assert!(
        (above_x - (handle.bounds().left() + x)).abs() < 8.0,
        "{above_x}"
    );
}

#[test]
fn text_input_aligned() {
    let (mut h, field) = H::open(80.0, |cx| Field {
        input: cx.new_entity(|cx| {
            TextInput::new(
                cx,
                TextInputOptions {
                    text: "Zażółć".into(),
                    ..Default::default()
                },
            )
        }),
    });
    let input = field.read(&h.app).input.clone();
    let focus = input.read(&h.app).focus_handle();
    h.with(|w, _| focus.focus(w));
    let t = input.read(&h.app);
    let (layout, bounds) = (t.layout().expect("a layout"), t.bounds().expect("bounds"));
    let caret_end = bounds.left() + layout.caret_x(t.text().len(), CaretAffinity::Downstream);
    assert!(
        (caret_end - (ROW_LEFT + ROW_WIDTH)).abs() < 1.0,
        "{caret_end}"
    );
    let (ink_left, ink_right) = ink_columns(&h.tw, 10, 40);
    assert!(
        (ink_right as f32 - (ROW_LEFT + ROW_WIDTH)).abs() < 4.0,
        "{ink_right}"
    );
    // A click on the first letter puts the caret before it.
    let y = bounds.center().y;
    h.tw.simulate_click(&mut h.app, pt(ink_left as f32 + 1.0, y));
    assert_eq!(input.read(&h.app).selection().focus, 0);
}

/// A long paragraph in a narrow column clamped to one line.
struct Clamped {
    handle: TextLayoutHandle,
    lines: usize,
    nowrap: bool,
}

impl Default for Clamped {
    fn default() -> Self {
        Clamped {
            handle: TextLayoutHandle::new(),
            lines: 1,
            nowrap: false,
        }
    }
}

const LONG: &str = "Zażółć gęślą jaźń, chrząszcz brzmi w trzcinie";

impl Render for Clamped {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(WHITE).p(ROW_LEFT).child(
            div()
                .id("cell")
                .flex_col()
                .w(120.0)
                .text_size(16.0)
                .text_color(BLACK)
                .font_family("Brulion Inter")
                .line_clamp(self.lines)
                .when(self.nowrap, |d| d.whitespace_nowrap())
                .child(text(LONG).track_layout(&self.handle)),
        )
    }
}

#[test]
fn line_clamp_ends_with_an_ellipsis() {
    let (mut h, clamped) = H::open(120.0, |_| Clamped::default());
    h.with(|w, _| w.set_accessibility_enabled(true));
    let handle = clamped.read(&h.app).handle.clone();
    let layout = handle.layout().expect("a layout");
    assert!(layout.truncated());
    assert_eq!(layout.lines().len(), 1);
    // One line tall, inside its column, and the ink of the ellipsis at the line's end.
    assert_eq!(handle.bounds().height(), layout.lines()[0].height);
    let (_, ink_right) = ink_columns(&h.tw, 10, 40);
    assert!(ink_right <= (ROW_LEFT + 120.0) as i32);
    // (The ellipsis' dots: ink up to its side bearing before the line's end.)
    let end = handle.bounds().left() + layout.lines()[0].width;
    assert!(
        ink_right as f32 > end - 6.0 && ink_right as f32 <= end + 1.0,
        "{ink_right} / {end}"
    );
    // A screen reader reads it all.
    assert!(
        h.window()
            .accessibility_tree()
            .nodes()
            .iter()
            .any(|n| n.name == LONG)
    );
    // Two lines: taller, still clamped.
    clamped.update(&mut h.app, |c, cx| {
        c.lines = 2;
        cx.notify();
    });
    h.tw.settle(&mut h.app);
    let layout = clamped.read(&h.app).handle.layout().expect("a layout");
    assert_eq!(layout.lines().len(), 2);
    assert!(layout.truncated());
}

/// Not wrapping and clamped (CSS's nowrap with text-overflow: ellipsis): the line cut at its box's
/// width with "…", not at a word's end.
#[test]
fn nowrap_cut_at_its_box() {
    let (mut h, clamped) = H::open(120.0, |_| Clamped {
        nowrap: true,
        ..Default::default()
    });
    let layout = clamped.read(&h.app).handle.layout().expect("a layout");
    assert!(layout.truncated());
    let line = &layout.lines()[0];
    assert!(line.width <= 120.01 && line.width > 110.0, "{}", line.width);
    let (_, ink_right) = ink_columns(&h.tw, 10, 40);
    assert!(ink_right <= (ROW_LEFT + 120.0) as i32);
    // Unclamped it runs on past its box (cut by nothing).
    clamped.update(&mut h.app, |c, cx| {
        c.lines = 0;
        cx.notify();
    });
    h.tw.settle(&mut h.app);
    let layout = clamped.read(&h.app).handle.layout().expect("a layout");
    assert!(!layout.truncated());
    assert!(layout.lines()[0].width > 200.0);
}
