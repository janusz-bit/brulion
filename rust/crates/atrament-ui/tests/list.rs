//! tst_atrament_list's cases (and tst_atrament_ui's uniformListIsVirtual) in Rust: RowHeights'
//! sums, a virtual list measuring what it shows, the anchor keeping the screen still, hidden
//! rows, the end of the list, a new width, scroll_to_row, rows inserted in front of the anchor, a
//! finger's drag, the accessibility list, a header and a footer, a font that comes later, a part
//! of a row scrolled to or kept in view, the list's text style when it measures, an aria-hidden
//! row, the rows' layouts kept across frames.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use atrament_base::{Color, Size, pt, rgb};
use atrament_layout::MemoStats;
use atrament_text::{FontCollection, FontSource};
use atrament_ui::list::{
    ListHandle, ListPosition, RowExtents, RowHeights, RowPart, RowPartResolver, list, uniform_list,
};
use atrament_ui::testplatform::{TestPlatform, TestWindow, ms};
use atrament_ui::*;
use common::{BLUE, GREEN, Harness, RED, font_dir, near};

#[test]
fn row_heights() {
    let mut rows = RowHeights::new(5, 10.0);
    assert_eq!(rows.count(), 5);
    assert_eq!(rows.total(), 50.0);
    assert_eq!(rows.measured_count(), 0);
    rows.set_measured(2, 30.5);
    assert!(rows.is_measured(2));
    assert_eq!(rows.measured_count(), 1);
    assert_eq!(rows.offset_of(0), 0.0);
    assert_eq!(rows.offset_of(3), 50.5);
    assert_eq!(rows.offset_of(5), 70.5);
    assert_eq!(rows.offset_of(99), 70.5);
    for (y, row) in [
        (-5.0, 0),
        (0.0, 0),
        (9.9, 0),
        (10.0, 1),
        (20.0, 2),
        (50.4, 2),
        (50.5, 3),
        (70.5, 4),
        (1e9, 4),
    ] {
        assert_eq!(rows.row_at(y), row, "{y}");
    }
    // Fractions sum exactly (1/64 px): no drift after many updates.
    for k in 0..1001 {
        rows.set_height(1, if k % 2 == 1 { 0.1 } else { 13.37 }, true);
    }
    assert_eq!(rows.offset_of(2), 10.0 + 13.375);
    assert_eq!(RowHeights::default().row_at(0.0), 0);
    assert_eq!(RowHeights::new(3, 0.0).row_at(5.0), 3);
}

#[test]
fn row_heights_hidden_and_edits() {
    let mut rows = RowHeights::new(6, 10.0);
    rows.hide(0);
    rows.hide(2);
    rows.hide(3);
    assert!(rows.is_hidden(2));
    assert!(!rows.is_hidden(1));
    assert_eq!(rows.row_at(0.0), 1);
    assert_eq!(rows.row_at(10.0), 4);
    assert_eq!(rows.offset_of(4), 10.0);
    rows.set_measured(1, 25.0);
    rows.mark_all_estimated();
    assert!(!rows.is_measured(1));
    assert_eq!(rows.height_of(1), 25.0);
    assert!(rows.is_hidden(2));
    assert_eq!(rows.measured_count(), 3);
    rows.insert(1, 2, 5.0);
    assert_eq!(rows.count(), 8);
    assert_eq!(rows.offset_of(3), 10.0);
    assert_eq!(rows.row_at(7.0), 2);
    rows.remove(0, 3);
    assert_eq!(rows.count(), 5);
    assert_eq!(rows.height_of(0), 25.0);
    assert_eq!(rows.total(), 45.0);
    rows.remove(4, 100);
    assert_eq!(rows.count(), 4);
    rows.insert(100, 1, 7.0);
    assert_eq!(rows.height_of(4), 7.0);
    rows.set_estimated(0);
    assert!(!rows.is_measured(0));
    rows.set_height(1, -3.0, true);
    assert_eq!(rows.height_of(1), 0.0);
}

/// Rows 20, 40 or 60 px tall (by index), estimated at `estimate`; the marked row red, the others
/// green and blue in turn.
struct Blocks {
    heights: Rc<RefCell<RowHeights>>,
    handle: ListHandle,
    marked: Rc<RefCell<usize>>,
    rendered: Rc<RefCell<usize>>,
    height: fn(usize) -> f32,
}

impl Blocks {
    fn new(count: usize, estimate: f32) -> Blocks {
        Blocks {
            heights: Rc::new(RefCell::new(RowHeights::new(count, estimate))),
            handle: ListHandle::new(),
            marked: Rc::new(RefCell::new(usize::MAX)),
            rendered: Rc::new(RefCell::new(0)),
            height: |i| 20.0 * (1 + i % 3) as f32,
        }
    }
    fn heights(&self) -> std::cell::Ref<'_, RowHeights> {
        self.heights.borrow()
    }
}

impl Render for Blocks {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (marked, rendered, height) = (self.marked.clone(), self.rendered.clone(), self.height);
        div().size_full().flex_col().child(
            list("blocks", self.heights.clone(), move |i, _, _| {
                *rendered.borrow_mut() += 1;
                let colour = if i == *marked.borrow() {
                    RED
                } else if i % 2 == 1 {
                    BLUE
                } else {
                    GREEN
                };
                div().h(height(i)).bg(colour).into_any()
            })
            .track_scroll(&self.handle)
            .aria_label("Bloki")
            .flex_1(),
        )
    }
}

fn open_blocks(
    h: &mut Harness,
    b: Blocks,
) -> (Entity<Blocks>, atrament_ui::testplatform::TestWindow) {
    let blocks = h.app.new_entity(move |_| b);
    let tw = h.open(&blocks, 100.0, 200.0);
    (blocks, tw)
}

fn is(tw: &atrament_ui::testplatform::TestWindow, x: i32, y: i32, c: Color) -> bool {
    near(tw.pixel(x, y), c)
}

#[test]
fn measures_only_what_it_shows() {
    let mut h = Harness::new();
    let (blocks, tw) = open_blocks(&mut h, Blocks::new(100000, 30.0));
    let b = blocks.read(&h.app);
    let rendered = *b.rendered.borrow();
    assert!(rendered > 0 && rendered <= 20, "{rendered}");
    let measured = b.heights().measured_count();
    assert!((6..=8).contains(&measured), "{measured}");
    assert_eq!(b.heights().height_of(2), 60.0);
    assert!(is(&tw, 50, 10, GREEN));
    assert!(is(&tw, 50, 30, BLUE));
    assert!(is(&tw, 50, 100, GREEN));
    assert!(is(&tw, 50, 130, BLUE));
    let (r, heights, handle) = (b.rendered.clone(), b.heights.clone(), b.handle.clone());
    let before = *r.borrow();
    tw.simulate_scroll(
        &mut h.app,
        pt(50.0, 50.0),
        pt(0.0, 30.0 * 50000.0),
        Modifiers::NONE,
    );
    assert!(*r.borrow() - before <= 20);
    assert!(heights.borrow().measured_count() <= 20);
    tw.simulate_scroll(&mut h.app, pt(50.0, 50.0), pt(0.0, 1e9), Modifiers::NONE);
    assert!(is(&tw, 50, 195, BLUE));
    assert!(heights.borrow().is_measured(99999));
    assert_eq!(handle.scroll().offset.y, heights.borrow().total() - 200.0);
}

#[test]
fn anchor_keeps_the_screen_still() {
    let mut h = Harness::new();
    let b = Blocks::new(1000, 100.0);
    *b.marked.borrow_mut() = 500;
    let (handle, heights) = (b.handle.clone(), b.heights.clone());
    let (blocks, tw) = open_blocks(&mut h, b);
    handle.scroll_to_row(500, ListPosition::Start);
    blocks.update(&mut h.app, |_, cx| cx.notify());
    tw.settle(&mut h.app);
    assert!(is(&tw, 50, 1, RED));
    assert_eq!(handle.anchor_row(), 500);
    assert!(!heights.borrow().is_measured(499));
    tw.simulate_scroll(&mut h.app, pt(50.0, 50.0), pt(0.0, -30.0), Modifiers::NONE);
    assert!(is(&tw, 50, 29, BLUE));
    assert!(is(&tw, 50, 31, RED));
    assert!(heights.borrow().is_measured(499));
    assert!(is(&tw, 50, 89, RED));
    assert!(!is(&tw, 50, 91, RED));
    tw.simulate_scroll(&mut h.app, pt(50.0, 50.0), pt(0.0, -100.0), Modifiers::NONE);
    assert!(is(&tw, 50, 131, RED));
    assert!(!is(&tw, 50, 129, RED));
}

#[test]
fn hidden_rows_are_skipped() {
    let mut h = Harness::new();
    let mut b = Blocks::new(10, 20.0);
    b.height = |_| 20.0;
    *b.marked.borrow_mut() = 4;
    for r in 1..=3 {
        b.heights.borrow_mut().hide(r);
    }
    let heights = b.heights.clone();
    let (_blocks, tw) = open_blocks(&mut h, b);
    assert!(is(&tw, 50, 10, GREEN));
    assert!(is(&tw, 50, 30, RED));
    assert!(heights.borrow().is_hidden(2));
    assert_eq!(heights.borrow().total(), 7.0 * 20.0);
}

#[test]
fn end_of_the_list() {
    let mut h = Harness::new();
    let b = Blocks::new(300, 200.0);
    *b.marked.borrow_mut() = 299;
    let (handle, heights) = (b.handle.clone(), b.heights.clone());
    let (_blocks, tw) = open_blocks(&mut h, b);
    tw.simulate_scroll(&mut h.app, pt(50.0, 50.0), pt(0.0, 1e7), Modifiers::NONE);
    tw.settle(&mut h.app);
    assert!(is(&tw, 50, 199, RED));
    assert!(is(&tw, 50, 141, RED));
    assert!(!is(&tw, 50, 139, RED));
    assert_eq!(handle.scroll().offset.y + 200.0, heights.borrow().total());
    // A list shorter than its view: at the top, nothing to scroll.
    let mut small = Harness::new();
    let few = Blocks::new(2, 500.0);
    let (handle, heights) = (few.handle.clone(), few.heights.clone());
    let (_few, tw) = open_blocks(&mut small, few);
    assert_eq!(heights.borrow().total(), 60.0);
    assert_eq!(handle.scroll().offset.y, 0.0);
    tw.simulate_scroll(
        &mut small.app,
        pt(50.0, 50.0),
        pt(0.0, 100.0),
        Modifiers::NONE,
    );
    assert_eq!(handle.scroll().offset.y, 0.0);
    assert!(is(&tw, 50, 10, GREEN));
}

#[test]
fn scroll_to_end() {
    let mut h = Harness::new();
    let b = Blocks::new(300, 200.0);
    *b.marked.borrow_mut() = 299;
    let (handle, heights, marked) = (b.handle.clone(), b.heights.clone(), b.marked.clone());
    let (blocks, tw) = open_blocks(&mut h, b);
    handle.scroll_to_row(5, ListPosition::Start);
    handle.scroll_to_end();
    blocks.update(&mut h.app, |_, cx| cx.notify());
    tw.settle(&mut h.app);
    assert!(is(&tw, 50, 199, RED));
    assert!(is(&tw, 50, 141, RED));
    assert_eq!(handle.scroll().offset.y + 200.0, heights.borrow().total());
    heights.borrow_mut().insert(300, 1, 200.0);
    *marked.borrow_mut() = 300;
    blocks.update(&mut h.app, |_, cx| cx.notify());
    tw.settle(&mut h.app);
    assert!(is(&tw, 50, 199, RED));
    assert!(is(&tw, 50, 181, RED));
    assert!(!is(&tw, 50, 179, RED));
    tw.simulate_scroll(&mut h.app, pt(50.0, 50.0), pt(0.0, -100.0), Modifiers::NONE);
    tw.settle(&mut h.app);
    let y = handle.scroll().offset.y;
    heights.borrow_mut().insert(301, 1, 200.0);
    blocks.update(&mut h.app, |_, cx| cx.notify());
    tw.settle(&mut h.app);
    assert_eq!(handle.scroll().offset.y, y);
}

/// Paragraphs that wrap: their height follows the width.
struct Paragraphs {
    heights: Rc<RefCell<RowHeights>>,
    width: f32,
    text_size: f32,
}

impl Render for Paragraphs {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let size = self.text_size;
        div().size_full().child(
            list("text", self.heights.clone(), move |i, _, _| {
                div()
                    .text_size(size)
                    .font_family("Brulion Inter")
                    .child(format!(
                        "Akapit {}: zażółć gęślą jaźń, pchnąć w tę łódź jeża",
                        i % 10
                    ))
                    .into_any()
            })
            .w(self.width)
            .h_full(),
        )
    }
}

#[test]
fn new_width_measures_again() {
    let mut h = Harness::new();
    let heights = Rc::new(RefCell::new(RowHeights::new(50, 24.0)));
    let p = h.app.new_entity({
        let heights = heights.clone();
        move |_| Paragraphs {
            heights,
            width: 400.0,
            text_size: 16.0,
        }
    });
    let tw = h.open(&p, 600.0, 300.0);
    let wide = heights.borrow().height_of(0);
    assert!(heights.borrow().is_measured(0));
    p.update(&mut h.app, |p, cx| {
        p.width = 120.0;
        cx.notify();
    });
    tw.settle(&mut h.app);
    let rows = heights.borrow();
    assert!(
        rows.height_of(0) > wide * 2.0,
        "{wide} → {}",
        rows.height_of(0)
    );
    assert!(rows.is_measured(0));
    assert!(!rows.is_measured(10));
    assert_eq!(rows.height_of(10), wide);
    assert_eq!(rows.height_of(40), 24.0);
}

#[test]
fn scroll_to_row() {
    // Row 400 is 40 px (400 % 3 == 1).
    for (position, top) in [
        (ListPosition::Start, 0),
        (ListPosition::Center, 80),
        (ListPosition::End, 160),
        (ListPosition::Nearest, 160),
    ] {
        let mut h = Harness::new();
        let b = Blocks::new(1000, 37.0);
        *b.marked.borrow_mut() = 400;
        let handle = b.handle.clone();
        let (blocks, tw) = open_blocks(&mut h, b);
        handle.scroll_to_row(400, position);
        blocks.update(&mut h.app, |_, cx| cx.notify());
        tw.settle(&mut h.app);
        assert!(is(&tw, 50, top + 1, RED), "{position:?}");
        assert!(is(&tw, 50, top + 39, RED), "{position:?}");
        if top > 0 {
            assert!(!is(&tw, 50, top - 1, RED));
        }
        if top + 40 < 200 {
            assert!(!is(&tw, 50, top + 41, RED));
        }
        let y = handle.scroll().offset.y;
        handle.scroll_to_row(400, ListPosition::Nearest);
        blocks.update(&mut h.app, |_, cx| cx.notify());
        tw.settle(&mut h.app);
        assert_eq!(handle.scroll().offset.y, y);
    }
}

#[test]
fn rows_inserted_in_front() {
    let mut h = Harness::new();
    let mut b = Blocks::new(100, 20.0);
    b.height = |_| 20.0;
    *b.marked.borrow_mut() = 50;
    let (handle, heights, marked) = (b.handle.clone(), b.heights.clone(), b.marked.clone());
    let (blocks, tw) = open_blocks(&mut h, b);
    let redraw = |h: &mut Harness| {
        blocks.update(&mut h.app, |_, cx| cx.notify());
        tw.settle(&mut h.app);
    };
    handle.scroll_to_row(50, ListPosition::Start);
    redraw(&mut h);
    assert!(is(&tw, 50, 1, RED));
    heights.borrow_mut().insert(10, 5, 20.0);
    handle.rows_inserted(10, 5);
    *marked.borrow_mut() = 55;
    redraw(&mut h);
    assert!(is(&tw, 50, 1, RED));
    assert_eq!(handle.anchor_row(), 55);
    heights.borrow_mut().remove(0, 30);
    handle.rows_removed(0, 30);
    *marked.borrow_mut() = 25;
    redraw(&mut h);
    assert!(is(&tw, 50, 1, RED));
    handle.scroll_to_row(0, ListPosition::Start);
    redraw(&mut h);
    heights.borrow_mut().insert(0, 1, 20.0);
    handle.rows_inserted(0, 1);
    *marked.borrow_mut() = 0;
    redraw(&mut h);
    assert!(is(&tw, 50, 1, RED));
}

#[test]
fn finger_drag() {
    let mut h = Harness::new();
    let b = Blocks::new(1000, 40.0);
    let handle = b.handle.clone();
    let (_blocks, tw) = open_blocks(&mut h, b);
    // A slow drag of 120 px (no fling): the content follows the finger.
    tw.simulate_touch_drag(
        &mut h.app,
        pt(50.0, 180.0),
        pt(50.0, 60.0),
        ms(600),
        12,
        true,
    );
    tw.advance(&mut h.app, ms(500));
    let y = handle.scroll().offset.y;
    assert!(y > 100.0 && y < 140.0, "{y}");
    // A flick: the fling carries on.
    tw.simulate_touch_drag(&mut h.app, pt(50.0, 180.0), pt(50.0, 20.0), ms(60), 4, true);
    let released = handle.scroll().offset.y;
    tw.advance(&mut h.app, ms(1000));
    let after = handle.scroll().offset.y;
    assert!(after > released + 100.0, "{released} → {after}");
}

#[test]
fn accessibility() {
    let mut h = Harness::new();
    let b = Blocks::new(500, 30.0);
    b.heights.borrow_mut().hide(1);
    let (_blocks, tw) = open_blocks(&mut h, b);
    h.with_window(&tw, |w, _| w.set_accessibility_enabled(true));
    let tree = h.window(&tw).accessibility_tree();
    let list = tree
        .nodes()
        .iter()
        .find(|n| n.role == Role::List)
        .expect("a list");
    assert_eq!(list.name, "Bloki");
    assert_eq!(list.row_count, 500);
    assert!(list.scrolls);
    assert!(list.children.len() >= 5);
    assert_eq!(tree.child(list, 0).unwrap().row_index, 0);
    assert_eq!(tree.child(list, 1).unwrap().row_index, 2);
    assert_eq!(tree.child(list, 1).unwrap().bounds.top(), 20.0);
}

/// A header (red) and a footer (green), rows blue: 20 px each.
struct Edged {
    heights: Rc<RefCell<RowHeights>>,
    handle: ListHandle,
    header: f32,
    footer: f32,
}

const NAVY: Color = rgb(0x000080);

impl Render for Edged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (header, footer) = (self.header, self.footer);
        div().size_full().flex_col().child(
            list("edged", self.heights.clone(), |i, _, _| {
                div()
                    .h(20.0)
                    .bg(if i % 2 == 1 { BLUE } else { NAVY })
                    .into_any()
            })
            .header(move |_, _| div().h(header).bg(RED).into_any())
            .footer(move |_, _| div().h(footer).bg(GREEN).into_any())
            .track_scroll(&self.handle)
            .flex_1(),
        )
    }
}

#[test]
fn header_and_footer() {
    let mut h = Harness::new();
    let heights = Rc::new(RefCell::new(RowHeights::new(100, 20.0)));
    let handle = ListHandle::new();
    let edged = h.app.new_entity({
        let (heights, handle) = (heights.clone(), handle.clone());
        move |_| Edged {
            heights,
            handle,
            header: 50.0,
            footer: 70.0,
        }
    });
    let tw = h.open(&edged, 100.0, 200.0);
    assert!(is(&tw, 50, 1, RED));
    assert!(is(&tw, 50, 49, RED));
    assert!(is(&tw, 50, 51, NAVY));
    assert_eq!(heights.borrow().offset_of(1), 20.0);
    assert_eq!(handle.scroll().content.height, 50.0 + 100.0 * 20.0 + 70.0);
    let set_header = |h: &mut Harness, v: f32| {
        edged.update(&mut h.app, |e, cx| {
            e.header = v;
            cx.notify();
        });
        tw.settle(&mut h.app);
    };
    set_header(&mut h, 90.0);
    assert!(is(&tw, 50, 1, RED));
    assert!(is(&tw, 50, 89, RED));
    assert!(is(&tw, 50, 91, NAVY));
    tw.simulate_scroll(&mut h.app, pt(50.0, 100.0), pt(0.0, 400.0), Modifiers::NONE);
    let before = tw.image();
    set_header(&mut h, 140.0);
    let mut differ = 0;
    for y in 0..200 {
        for x in 0..80 {
            if tw.pixel(x, y).b != before.at(x, y).b {
                differ += 1;
            }
        }
    }
    assert_eq!(differ, 0);
    handle.scroll_to_row(0, ListPosition::Start);
    set_header(&mut h, 140.0);
    assert!(is(&tw, 50, 1, NAVY));
    handle.scroll_to_top();
    set_header(&mut h, 140.0);
    assert!(is(&tw, 50, 1, RED));
    assert_eq!(handle.scroll().offset.y, 0.0);
    tw.simulate_scroll(&mut h.app, pt(50.0, 100.0), pt(0.0, 1e7), Modifiers::NONE);
    assert!(is(&tw, 50, 199, GREEN));
    assert!(is(&tw, 50, 131, GREEN));
    assert!(is(&tw, 50, 129, BLUE));
    h.with_window(&tw, |w, _| w.set_accessibility_enabled(true));
    for n in h.window(&tw).accessibility_tree().nodes() {
        if n.role == Role::ListItem {
            assert!((0..100).contains(&n.row_index));
        }
    }
    // An empty list shows both.
    let mut empty = Harness::new();
    let none = empty.app.new_entity(|_| Edged {
        heights: Rc::new(RefCell::new(RowHeights::new(0, 20.0))),
        handle: ListHandle::new(),
        header: 50.0,
        footer: 70.0,
    });
    let tw = empty.open(&none, 100.0, 200.0);
    assert!(is(&tw, 50, 10, RED));
    assert!(is(&tw, 50, 60, GREEN));
}

struct BigList {
    rendered: Rc<RefCell<usize>>,
}

impl Render for BigList {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let rendered = self.rendered.clone();
        div().size_full().flex_col().child(
            uniform_list("rows", 100000, move |i, _, _| {
                *rendered.borrow_mut() += 1;
                div()
                    .h(20.0)
                    .bg(if i % 2 == 1 { RED } else { GREEN })
                    .into_any()
            })
            .item_height(20.0)
            .flex_1(),
        )
    }
}

#[test]
fn uniform_list_is_virtual() {
    let mut h = Harness::new();
    let rendered = Rc::new(RefCell::new(0));
    let view = h.app.new_entity({
        let rendered = rendered.clone();
        move |_| BigList { rendered }
    });
    let tw = h.open(&view, 100.0, 200.0);
    let first = *rendered.borrow();
    assert!(first > 0 && first <= 12, "{first}");
    assert!(is(&tw, 50, 5, GREEN));
    assert!(is(&tw, 50, 25, RED));
    tw.simulate_scroll(
        &mut h.app,
        pt(50.0, 50.0),
        pt(0.0, 20.0 * 50000.0),
        Modifiers::NONE,
    );
    assert!(is(&tw, 50, 5, GREEN));
    assert!(*rendered.borrow() - first <= 24);
    tw.simulate_scroll(
        &mut h.app,
        pt(50.0, 50.0),
        pt(0.0, 20.0 * 1e6),
        Modifiers::NONE,
    );
    assert!(is(&tw, 50, 195, RED));
}

fn memo_stats(app: &mut App, tw: &TestWindow) -> atrament_layout::MemoStats {
    app.update_window(tw.id, |w, _| w.layout_engine().memo_stats())
        .expect("the window")
}

/// Lines in Brulion Literata (a later font: Inter draws them until it comes), each its own row.
struct LaterFontLines {
    heights: Rc<RefCell<RowHeights>>,
    handle: ListHandle,
}

impl Render for LaterFontLines {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            list("lines", self.heights.clone(), |i, _, _| {
                div()
                    .font_family("Brulion Literata")
                    .text_size(20.0)
                    .child(format!("Wiersz {}", i % 10))
                    .into_any()
            })
            .track_scroll(&self.handle)
            .w(300.0)
            .h_full(),
        )
    }
}

fn inter_only() -> FontCollection {
    let mut f = FontCollection::new();
    let inter = font_dir().join("ui/BrulionInter-Regular.ttf");
    assert_eq!(f.add_font_file(inter).len(), 1);
    f
}

/// A window of 400 × 300 with the lines; the heights and the handle shared with the view.
fn open_lines(fonts: FontCollection) -> (App, TestWindow, Rc<RefCell<RowHeights>>, ListHandle) {
    let platform = TestPlatform::new();
    let mut app = App::new(platform.clone(), fonts);
    let heights = Rc::new(RefCell::new(RowHeights::new(200, 10.0)));
    let handle = ListHandle::new();
    let lines = {
        let (heights, handle) = (heights.clone(), handle.clone());
        app.new_entity(move |_| LaterFontLines { heights, handle })
    };
    let size = Size {
        width: 400.0,
        height: 300.0,
    };
    let tw = platform.open_window(&mut app, size, 1.0, lines.view());
    tw.settle(&mut app);
    (app, tw, heights, handle)
}

/// A font that comes later lays the rows out anew: the list's measured heights were the
/// fallback's, so the next frame measures the rows in view again (as the list with the font from
/// the start does) and the rows below them follow; the rows out of view are estimates until they
/// are shown.
#[test]
fn later_font_measures_again() {
    let literata = font_dir().join("ui/BrulionLiterata-Regular.ttf");
    let mut with_literata = inter_only();
    assert_eq!(with_literata.add_font_file(&literata).len(), 1);
    let (_ref_app, _ref_window, reference, _) = open_lines(with_literata);
    let literata_row = reference.borrow().height_of(0);

    let (mut app, tw, rows, handle) = open_lines(inter_only());
    let inter_row = rows.borrow().height_of(0);
    assert!(
        (inter_row - literata_row).abs() >= 1.0,
        "Inter {inter_row}, Literata {literata_row}"
    );
    // Further down: the rows at the top measured with the fallback, out of view.
    handle.scroll_to_row(100, ListPosition::Start);
    app.refresh_windows();
    tw.settle(&mut app);
    assert!(rows.borrow().is_measured(0));
    assert_eq!(rows.borrow().height_of(100), inter_row);

    // (The rows' kept layouts were made with the fallback: the fonts' generation is in their key.)
    let misses_before = memo_stats(&mut app, &tw).misses;
    app.add_fonts(&[FontSource::File(literata)]);
    assert_eq!(tw.settle(&mut app), 1);
    assert!(memo_stats(&mut app, &tw).misses > misses_before);
    // The rows in view measured with the font, as the list that had it from the start; the view
    // still on row 100.
    assert_eq!(handle.anchor_row(), 100);
    {
        let rows = rows.borrow();
        for row in 100..104 {
            assert!(rows.is_measured(row), "{row}");
            assert_eq!(rows.height_of(row), literata_row, "{row}");
            let next = rows.offset_of(row + 1) - rows.offset_of(row);
            assert_eq!(next, literata_row, "{row}");
        }
        // Measured with the fallback and out of view now: an estimate until it is shown again.
        assert!(!rows.is_measured(0));
    }
    handle.scroll_to_top();
    app.refresh_windows();
    tw.settle(&mut app);
    let rows = rows.borrow();
    assert!(rows.is_measured(0));
    assert_eq!(rows.height_of(0), literata_row);
    assert_eq!(rows.offset_of(3), 3.0 * literata_row);
}

#[test]
fn scroll_to_row_part() {
    // Rows of 100 px in a view of 200: a part of row 50 (a block inside a journal day) shown.
    let mut h = Harness::new();
    let mut b = Blocks::new(100, 37.0);
    b.height = |_| 100.0;
    *b.marked.borrow_mut() = 50;
    let (handle, rendered) = (b.handle.clone(), b.rendered.clone());
    let (blocks, tw) = open_blocks(&mut h, b);
    let asked = Rc::new(RefCell::new(0));
    let rendered_when_asked = Rc::new(RefCell::new(usize::MAX));
    let part = |top: f32, height: f32| -> RowPartResolver {
        let (asked, rendered, when) =
            (asked.clone(), rendered.clone(), rendered_when_asked.clone());
        Rc::new(move |_: &mut Window| {
            *asked.borrow_mut() += 1;
            *when.borrow_mut() = *rendered.borrow();
            Some(RowPart { top, height })
        })
    };
    let redraw = |h: &mut Harness| {
        blocks.update(&mut h.app, |_, cx| cx.notify());
        tw.settle(&mut h.app);
    };
    // Start: the part's top (60 px into the row) at the view's top — asked once the row was laid
    // out.
    let rendered_before = *rendered.borrow();
    handle.scroll_to_row_part(50, part(60.0, 20.0), ListPosition::Start, 0.0, 0.0);
    redraw(&mut h);
    assert_eq!(*asked.borrow(), 1);
    assert!(*rendered_when_asked.borrow() > rendered_before);
    assert!(is(&tw, 50, 1, RED));
    assert!(is(&tw, 50, 38, RED));
    assert!(!is(&tw, 50, 42, RED));
    // Nearest, the part above the view, 5 px of air above it: the row's top 5 px above the view's.
    handle.scroll_to_row_part(50, part(10.0, 10.0), ListPosition::Nearest, 5.0, 5.0);
    redraw(&mut h);
    assert!(is(&tw, 50, 1, RED));
    assert!(is(&tw, 50, 93, RED));
    assert!(!is(&tw, 50, 97, RED));
    // Nearest, the part below the view: its end and 10 px under it at the view's bottom.
    handle.scroll_to_row(40, ListPosition::Start);
    redraw(&mut h);
    handle.scroll_to_row_part(50, part(80.0, 20.0), ListPosition::Nearest, 0.0, 10.0);
    redraw(&mut h);
    assert!(is(&tw, 50, 92, RED));
    assert!(!is(&tw, 50, 88, RED));
    // Nearest, the part in view: nothing moves; no part known: the whole row.
    let y = handle.scroll().offset.y;
    handle.scroll_to_row_part(50, part(20.0, 20.0), ListPosition::Nearest, 0.0, 0.0);
    redraw(&mut h);
    assert_eq!(handle.scroll().offset.y, y);
    let none: RowPartResolver = Rc::new(|_: &mut Window| None);
    handle.scroll_to_row_part(50, none, ListPosition::Start, 0.0, 0.0);
    redraw(&mut h);
    assert!(is(&tw, 50, 1, RED));
    assert!(is(&tw, 50, 98, RED));
    assert!(!is(&tw, 50, 102, RED));
}

/// Rows of 100 px but row 50: a part of `above` px (blue), a red stripe of 20, 60 px under it —
/// a journal day whose blocks above the one on screen are laid out anew.
struct Parted {
    heights: Rc<RefCell<RowHeights>>,
    handle: ListHandle,
    above: Rc<Cell<f32>>,
}

/// The view kept on the red stripe of `Parted`, `into` px below its top.
fn keep_on_stripe(handle: &ListHandle, above: &Rc<Cell<f32>>, into: f32) {
    let above = above.clone();
    let part: RowPartResolver = Rc::new(move |_: &mut Window| {
        Some(RowPart {
            top: above.get(),
            height: 20.0,
        })
    });
    handle.anchor_on_part(50, part, into);
}

impl Render for Parted {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let above = self.above.get();
        div().size_full().flex_col().child(
            list("parted", self.heights.clone(), move |i, _, _| {
                if i != 50 {
                    return div().h(100.0).bg(GREEN).into_any();
                }
                div()
                    .flex_col()
                    .child(div().h(above).bg(BLUE))
                    .child(div().h(20.0).bg(RED))
                    .child(div().h(60.0).bg(BLUE))
                    .into_any()
            })
            .track_scroll(&self.handle)
            .flex_1(),
        )
    }
}

#[test]
fn anchor_on_a_part_of_a_row() {
    let mut h = Harness::new();
    let (handle, above) = (ListHandle::new(), Rc::new(Cell::new(40.0)));
    let parted = h.app.new_entity({
        let (handle, above) = (handle.clone(), above.clone());
        move |_| Parted {
            heights: Rc::new(RefCell::new(RowHeights::new(100, 100.0))),
            handle,
            above,
        }
    });
    let tw = h.open(&parted, 100.0, 200.0);
    let redraw = |h: &mut Harness| {
        parted.update(&mut h.app, |_, cx| cx.notify());
        tw.settle(&mut h.app);
    };
    handle.scroll_to_anchor(50, 40.0);
    redraw(&mut h);
    assert!(is(&tw, 50, 1, RED)); // the stripe at the view's top
    assert!(is(&tw, 50, 21, BLUE));
    // The part above it grows by 60 px: anchored on the row, the stripe goes down with it…
    above.set(100.0);
    redraw(&mut h);
    assert!(is(&tw, 50, 61, RED));
    // …kept on the part, it stays where it is.
    handle.scroll_to_anchor(50, 100.0);
    redraw(&mut h);
    assert!(is(&tw, 50, 1, RED));
    above.set(30.0);
    keep_on_stripe(&handle, &above, 0.0);
    redraw(&mut h);
    assert!(is(&tw, 50, 1, RED));
    assert!(is(&tw, 50, 21, BLUE));
    assert_eq!(handle.anchor_into(), 30.0);
    // A scroll meanwhile moves it by the scroll only: 10 px up, the part grown again.
    above.set(90.0);
    keep_on_stripe(&handle, &above, 0.0);
    tw.simulate_scroll(&mut h.app, pt(50.0, 50.0), pt(0.0, -10.0), Modifiers::NONE);
    assert!(is(&tw, 50, 11, RED));
    assert!(!is(&tw, 50, 9, RED));
    // For one frame only: the part changes again, nobody keeps the view on it — it goes with the
    // row.
    above.set(120.0);
    redraw(&mut h);
    assert!(is(&tw, 50, 41, RED));
    // A jump (scroll_to_row) wins over a part kept.
    keep_on_stripe(&handle, &above, 0.0);
    handle.scroll_to_row(10, ListPosition::Start);
    redraw(&mut h);
    assert_eq!(handle.anchor_row(), 10);
}

/// Three rows of "Zażółć" under the list's text size.
struct Sized {
    heights: Rc<RefCell<RowHeights>>,
    size: f32,
}

impl Render for Sized {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            list("sized", self.heights.clone(), |_, _, _| {
                div().child("Zażółć").into_any()
            })
            .text_size(self.size)
            .h_full(),
        )
    }
}

#[test]
fn text_style_reaches_measured_rows() {
    // The list's text size applies to its rows when they are measured (the first frame), not
    // only when they are painted: 32 px text is taller than 12 px text.
    let height = |size: f32| {
        let mut h = Harness::new();
        let heights = Rc::new(RefCell::new(RowHeights::new(3, 10.0)));
        let sized = h.app.new_entity({
            let heights = heights.clone();
            move |_| Sized { heights, size }
        });
        let _tw = h.open(&sized, 200.0, 200.0);
        heights.borrow().height_of(0)
    };
    let (small, big) = (height(12.0), height(32.0));
    assert!(big > small * 2.0, "{small} vs {big}");
}

/// Rows with text, the root of row 2 aria-hidden.
struct Hosting {
    heights: Rc<RefCell<RowHeights>>,
}

impl Render for Hosting {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            list("hosting", self.heights.clone(), |i, _, _| {
                div()
                    .h(30.0)
                    .child("Wiersz z tekstem")
                    .aria_hidden(i == 2)
                    .into_any()
            })
            .h_full(),
        )
    }
}

#[test]
fn hidden_row_root_has_no_item() {
    // A row whose root is aria-hidden (a hosted native item has it) is no list item; the others
    // keep theirs with their indices.
    let mut h = Harness::new();
    let hosting = h.app.new_entity(|_| Hosting {
        heights: Rc::new(RefCell::new(RowHeights::new(10, 30.0))),
    });
    let tw = h.open(&hosting, 100.0, 200.0);
    h.with_window(&tw, |w, _| w.set_accessibility_enabled(true));
    let items: Vec<i64> = h
        .window(&tw)
        .accessibility_tree()
        .nodes()
        .iter()
        .filter(|n| n.role == Role::ListItem)
        .map(|n| n.row_index)
        .collect();
    assert!(items.len() >= 5, "{items:?}");
    assert_eq!(&items[..3], &[0, 1, 3]);
}

/// The paragraphs in a window of 600 × 300.
fn open_paragraphs() -> (Harness, Entity<Paragraphs>, TestWindow) {
    let mut h = Harness::new();
    let p = h.app.new_entity(|_| Paragraphs {
        heights: Rc::new(RefCell::new(RowHeights::new(50, 24.0))),
        width: 400.0,
        text_size: 16.0,
    });
    let tw = h.open(&p, 600.0, 300.0);
    (h, p, tw)
}

/// The rows' layouts kept across frames (layout's memo): a frame with nothing changed lays no
/// row out again, nor does a scroll over rows like those shown, a new width every row; each
/// frame's scene is the one a window without the memo draws.
#[test]
fn rows_keep_their_layout_across_frames() {
    let (mut kept, a, kw) = open_paragraphs();
    let (mut fresh, b, fw) = open_paragraphs();
    let mut pair = [(&mut kept, &a, &kw), (&mut fresh, &b, &fw)];
    pair[1]
        .0
        .app
        .update_window(fw.id, |w, _| w.layout_engine().set_memo_enabled(false));
    // (A kept layout that differs panics.)
    pair[0]
        .0
        .app
        .update_window(kw.id, |w, _| w.layout_engine().set_memo_check(true));
    fn same_scenes(pair: &[(&mut Harness, &Entity<Paragraphs>, &TestWindow); 2]) {
        let k = pair[0].0.window(pair[0].2).scene();
        let f = pair[1].0.window(pair[1].2).scene();
        assert!(!k.primitives().is_empty());
        assert!(k.primitives() == f.primitives());
    }
    fn stats(pair: &mut [(&mut Harness, &Entity<Paragraphs>, &TestWindow); 2]) -> MemoStats {
        let (h, _, tw) = &mut pair[0];
        memo_stats(&mut h.app, tw)
    }
    same_scenes(&pair);
    let before = stats(&mut pair);
    for (h, _, tw) in pair.iter_mut() {
        h.app.refresh_windows();
        tw.settle(&mut h.app);
    }
    let after = stats(&mut pair);
    assert!(
        after.hits > before.hits + 5,
        "{} → {}",
        before.hits,
        after.hits
    );
    assert_eq!(after.misses, before.misses);
    same_scenes(&pair);
    // A scroll: the rows still shown are kept, and so are the ones it brings in — their texts
    // are those of rows shown before (the paragraphs repeat every ten rows), the same subtree at
    // the same width.
    let before = stats(&mut pair);
    for (h, _, tw) in pair.iter_mut() {
        tw.simulate_scroll(&mut h.app, pt(50.0, 50.0), pt(0.0, 90.0), Modifiers::NONE);
    }
    let after = stats(&mut pair);
    assert!(after.hits > before.hits);
    assert_eq!(after.misses, before.misses);
    same_scenes(&pair);
    // A new width: every row shown laid out again.
    let before = stats(&mut pair);
    for (h, p, tw) in pair.iter_mut() {
        p.update(&mut h.app, |p, cx| {
            p.width = 120.0;
            cx.notify();
        });
        tw.settle(&mut h.app);
    }
    assert!(stats(&mut pair).misses >= before.misses + 5);
    same_scenes(&pair);
    // Another scale: layout is in logical px, so the rows' layouts stay; the scene is the one
    // without the memo at that scale.
    for (h, _, tw) in pair.iter_mut() {
        tw.set_scale_factor(&mut h.app, 2.0);
        tw.settle(&mut h.app);
    }
    same_scenes(&pair);
    // Another text size (what rem would change): the texts' runs differ, every row laid out
    // again.
    let before = stats(&mut pair);
    for (h, p, tw) in pair.iter_mut() {
        p.update(&mut h.app, |p, cx| {
            p.text_size = 20.0;
            cx.notify();
        });
        tw.settle(&mut h.app);
    }
    assert!(stats(&mut pair).misses > before.misses);
    same_scenes(&pair);
    // Other fallback families: the same runs (their faces chosen by family) may shape with other
    // fonts now — the fonts' generation is in a text's key, every row laid out again.
    let before = stats(&mut pair);
    for (h, _, tw) in pair.iter_mut() {
        h.app
            .text_system()
            .borrow_mut()
            .fonts_mut()
            .set_fallback_families(&["Brulion Literata"]);
        h.app.refresh_windows();
        tw.settle(&mut h.app);
    }
    let after = stats(&mut pair);
    assert!(after.misses > before.misses);
    // (Only the window's root, which holds no text.)
    assert_eq!(after.hits, before.hits + 1);
    same_scenes(&pair);
}
