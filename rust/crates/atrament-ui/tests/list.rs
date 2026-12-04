//! tst_atrament_list's cases (and tst_atrament_ui's uniformListIsVirtual) in Rust: RowHeights'
//! sums, a virtual list measuring what it shows, the anchor keeping the screen still, hidden
//! rows, the end of the list, a new width, scroll_to_row, rows inserted in front of the anchor, a
//! finger's drag, the accessibility list, a header and a footer.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use atrament_base::{Color, pt, rgb};
use atrament_ui::list::{ListHandle, ListPosition, RowExtents, RowHeights, list, uniform_list};
use atrament_ui::testplatform::ms;
use atrament_ui::*;
use common::{BLUE, GREEN, Harness, RED, near};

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
}

impl Render for Paragraphs {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            list("text", self.heights.clone(), |i, _, _| {
                div()
                    .text_size(16.0)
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
