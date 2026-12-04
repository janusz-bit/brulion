//! tst_atrament_drag's cases in Rust (drags an element keeps for itself, a drag after a long
//! press, edge scrolling), and overlays: an anchored popup over everything, a tooltip after the
//! pointer rests.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use atrament_base::{Point, pt, rgb};
use atrament_ui::edgescroll::{EdgeScroller, edge_scroll_speed};
use atrament_ui::testplatform::{TestWindow, ms};
use atrament_ui::*;
use common::{GREEN, Harness, RED, WHITE};

/// 100 rows of 50 px in a 300 px scroll view; row 1 has a grip (claims its drag) at its left,
/// every row takes a long press that goes on as a drag (when `drag_on_long_press`), the page
/// follows the pointer's moves and releases.
struct Page {
    scroll: ScrollHandle,
    grip_downs: u32,
    moves: Vec<Point>,
    ups: u32,
    last_up_cancelled: bool,
    cancels: Rc<RefCell<u32>>,
    clicks: u32,
    long_pressed: Option<usize>,
    drag_on_long_press: bool,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<Div> = (0..100)
            .map(|i| {
                let row = div()
                    .id(ElementId::indexed("row", i as u64))
                    .h(50.0)
                    .flex_shrink_0()
                    .bg(if i % 2 == 1 {
                        rgb(0xff0000)
                    } else {
                        rgb(0x0000ff)
                    })
                    .on_click(cx.listener(|p: &mut Page, _: &ClickEvent, _, _| p.clicks += 1))
                    .on_long_press(cx.listener(
                        move |p: &mut Page, _: &Point, w: &mut Window, _| {
                            p.long_pressed = Some(i);
                            if p.drag_on_long_press {
                                w.drag_after_long_press();
                            }
                        },
                    ));
                if i == 1 {
                    row.child(
                        div()
                            .id("grip")
                            .size(44.0)
                            .claim_touch_drag()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(
                                    |p: &mut Page, _: &MouseDownEvent, w: &mut Window, _| {
                                        p.grip_downs += 1;
                                        w.stop_propagation();
                                    },
                                ),
                            ),
                    )
                } else {
                    row
                }
            })
            .collect();
        let cancels = self.cancels.clone();
        div()
            .size_full()
            .on_mouse_move(cx.listener(|p: &mut Page, e: &MouseMoveEvent, _, _| {
                if e.pressed_button == Some(MouseButton::Left) {
                    p.moves.push(e.position);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|p: &mut Page, e: &MouseUpEvent, _, _| {
                    p.ups += 1;
                    p.last_up_cancelled = e.cancelled;
                }),
            )
            // A cancelled release is dispatched over nothing: a window-level listener sees it.
            .child(
                canvas(move |_, w, _| {
                    let cancels = cancels.clone();
                    w.on_mouse_event(move |input, phase, _, _| {
                        if let PlatformInput::MouseUp(up) = input
                            && up.cancelled
                            && phase == DispatchPhase::Capture
                        {
                            *cancels.borrow_mut() += 1;
                        }
                    });
                })
                .absolute()
                .size(0.0),
            )
            .child(
                div()
                    .id("scroller")
                    .size_full()
                    .flex_col()
                    .overflow_y_scroll()
                    .hide_scrollbar()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
    }
}

fn page(h: &mut Harness, drag_on_long_press: bool) -> (Entity<Page>, TestWindow) {
    let page = h.app.new_entity(move |_| Page {
        scroll: ScrollHandle::new(),
        grip_downs: 0,
        moves: Vec::new(),
        ups: 0,
        last_up_cancelled: false,
        cancels: Rc::new(RefCell::new(0)),
        clicks: 0,
        long_pressed: None,
        drag_on_long_press,
    });
    let tw = h.open(&page, 200.0, 300.0);
    tw.set_rasterize(false);
    (page, tw)
}

const TOUCH: PointerKind = PointerKind::Touch;

#[test]
fn claimed_drag_is_the_elements() {
    let mut h = Harness::new();
    let (page, tw) = page(&mut h, true);
    let app = &mut h.app;
    tw.simulate_touch_down(app, pt(20.0, 70.0), TOUCH);
    assert_eq!(page.read(app).grip_downs, 1);
    for y in (90..=250).step_by(20) {
        tw.advance(app, ms(16));
        tw.simulate_touch_move(app, pt(20.0, y as f32), TOUCH);
    }
    assert_eq!(page.read(app).scroll.offset().y, 0.0);
    assert!(page.read(app).moves.len() >= 8);
    assert_eq!(page.read(app).moves.last().unwrap().y, 250.0);
    tw.advance(app, ms(800));
    assert_eq!(page.read(app).long_pressed, None);
    tw.simulate_touch_up(app, pt(20.0, 250.0), TOUCH);
    assert_eq!(page.read(app).ups, 1);
    assert!(!page.read(app).last_up_cancelled);
    assert_eq!(page.read(app).clicks, 0);
    assert_eq!(page.read(app).scroll.offset().y, 0.0);
}

#[test]
fn claimed_drag_cancelled() {
    let mut h = Harness::new();
    let (page, tw) = page(&mut h, true);
    let app = &mut h.app;
    tw.simulate_touch_down(app, pt(20.0, 70.0), TOUCH);
    tw.simulate_touch_move(app, pt(20.0, 120.0), TOUCH);
    tw.simulate_touch_cancel(app, pt(20.0, 120.0));
    assert_eq!(*page.read(app).cancels.borrow(), 1);
    assert_eq!(page.read(app).ups, 0);
    tw.simulate_touch_drag(app, pt(100.0, 250.0), pt(100.0, 70.0), ms(200), 8, true);
    assert!(page.read(app).scroll.offset().y > 100.0);
}

#[test]
fn unclaimed_drag_scrolls() {
    let mut h = Harness::new();
    let (page, tw) = page(&mut h, true);
    let app = &mut h.app;
    tw.simulate_touch_drag(app, pt(100.0, 250.0), pt(100.0, 70.0), ms(200), 8, true);
    assert!(page.read(app).scroll.offset().y > 100.0);
    assert_eq!(page.read(app).grip_downs, 0);
    assert!(page.read(app).moves.is_empty());
    assert_eq!(page.read(app).clicks, 0);
}

#[test]
fn drag_after_long_press() {
    let mut h = Harness::new();
    let (page, tw) = page(&mut h, true);
    let app = &mut h.app;
    tw.simulate_touch_down(app, pt(100.0, 120.0), TOUCH);
    tw.advance(app, ms(600));
    assert_eq!(page.read(app).long_pressed, Some(2));
    for y in (140..=280).step_by(20) {
        tw.advance(app, ms(16));
        tw.simulate_touch_move(app, pt(100.0, y as f32), TOUCH);
    }
    assert_eq!(page.read(app).scroll.offset().y, 0.0);
    assert!(page.read(app).moves.len() >= 7);
    assert_eq!(page.read(app).moves.last().unwrap().y, 280.0);
    let ups = page.read(app).ups;
    tw.simulate_touch_up(app, pt(100.0, 280.0), TOUCH);
    assert_eq!(page.read(app).ups, ups + 1);
    assert!(!page.read(app).last_up_cancelled);
    assert_eq!(page.read(app).clicks, 0);
    assert_eq!(page.read(app).scroll.offset().y, 0.0);
}

#[test]
fn long_press_without_drag_stays_still() {
    let mut h = Harness::new();
    let (page, tw) = page(&mut h, false);
    let app = &mut h.app;
    tw.simulate_touch_down(app, pt(100.0, 120.0), TOUCH);
    tw.advance(app, ms(600));
    assert_eq!(page.read(app).long_pressed, Some(2));
    let moves = page.read(app).moves.len();
    tw.simulate_touch_move(app, pt(100.0, 200.0), TOUCH);
    tw.simulate_touch_move(app, pt(100.0, 260.0), TOUCH);
    assert_eq!(page.read(app).moves.len(), moves);
    assert_eq!(page.read(app).scroll.offset().y, 0.0);
    tw.simulate_touch_up(app, pt(100.0, 260.0), TOUCH);
    assert_eq!(page.read(app).clicks, 0);
}

#[test]
fn edge_scroll_speed_as_the_cpp() {
    assert_eq!(edge_scroll_speed(250.0, 0.0, 500.0), 0.0);
    assert_eq!(edge_scroll_speed(57.0, 0.0, 500.0), 0.0);
    assert_eq!(edge_scroll_speed(55.0, 0.0, 500.0), -2.5);
    assert_eq!(edge_scroll_speed(0.0, 0.0, 500.0), -30.0);
    assert_eq!(edge_scroll_speed(-100.0, 0.0, 500.0), -40.0);
    assert_eq!(edge_scroll_speed(446.0, 0.0, 500.0), 3.0);
    assert_eq!(edge_scroll_speed(520.0, 0.0, 500.0), 40.0);
    assert_eq!(edge_scroll_speed(30.0, 0.0, 60.0), 0.0);
    assert_eq!(edge_scroll_speed(10.0, 0.0, 60.0), -5.0);
}

#[test]
fn edge_scroller_steps() {
    let mut h = Harness::new();
    let scroller = EdgeScroller::new();
    let steps = Rc::new(RefCell::new(Vec::new()));
    let step = |s: &Rc<RefCell<Vec<f32>>>| {
        let s = s.clone();
        move |dy: f32, _: &mut App| s.borrow_mut().push(dy)
    };
    scroller.update(&mut h.app, 10.0, step(&steps));
    assert!(scroller.running());
    h.platform.advance_clock(&mut h.app, ms(50));
    assert_eq!(*steps.borrow(), [10.0, 10.0, 10.0]);
    scroller.update(&mut h.app, -4.0, step(&steps));
    h.platform.advance_clock(&mut h.app, ms(16));
    assert_eq!(steps.borrow().len(), 4);
    assert_eq!(*steps.borrow().last().unwrap(), -4.0);
    scroller.update(&mut h.app, 0.0, step(&steps));
    assert!(!scroller.running());
    h.platform.advance_clock(&mut h.app, ms(100));
    assert_eq!(steps.borrow().len(), 4);
    scroller.update(&mut h.app, 5.0, step(&steps));
    scroller.stop();
    h.platform.advance_clock(&mut h.app, ms(100));
    assert_eq!(steps.borrow().len(), 4);
}

/// A button opening a menu (an anchored overlay) over a red panel that would take the click.
#[derive(Default)]
struct Menu {
    open: bool,
    picked: Option<usize>,
    panel_clicks: u32,
}

impl Render for Menu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let menu = self.open.then(|| {
            anchored().position(pt(180.0, 30.0)).child(
                div()
                    .id("menu")
                    .flex_col()
                    .w(80.0)
                    .bg(GREEN)
                    .block_mouse()
                    .children((0..3).map(|i| {
                        div()
                            .id(ElementId::indexed("item", i))
                            .h(20.0)
                            .on_click(cx.listener(move |m: &mut Menu, _: &ClickEvent, _, cx| {
                                m.picked = Some(i as usize);
                                m.open = false;
                                cx.notify();
                            }))
                    })),
            )
        });
        div()
            .size_full()
            .bg(WHITE)
            .child(
                div()
                    .id("open")
                    .absolute()
                    .left(150.0)
                    .top(0.0)
                    .w(50.0)
                    .h(30.0)
                    .on_click(cx.listener(|m: &mut Menu, _: &ClickEvent, _, cx| {
                        m.open = true;
                        cx.notify();
                    }))
                    .when_some(menu, |d, m| d.child(m)),
            )
            .child(
                div()
                    .id("panel")
                    .absolute()
                    .left(0.0)
                    .top(40.0)
                    .w(200.0)
                    .h(100.0)
                    .bg(RED)
                    .on_click(
                        cx.listener(|m: &mut Menu, _: &ClickEvent, _, _| m.panel_clicks += 1),
                    ),
            )
    }
}

#[test]
fn an_anchored_menu_is_over_everything_and_kept_in_the_window() {
    let mut h = Harness::new();
    let menu = h.app.new_entity(|_| Menu::default());
    let tw = h.open(&menu, 200.0, 150.0);
    tw.simulate_click(&mut h.app, pt(170.0, 10.0));
    assert!(menu.read(&h.app).open);
    // Its corner at x 180 would put it out on the right: flipped to the left of the point, over
    // the panel painted after the button.
    assert!(
        common::near(tw.pixel(150, 45), GREEN),
        "{:?}",
        tw.pixel(150, 45)
    );
    assert!(common::near(tw.pixel(90, 45), RED));
    // A click on its second item is the menu's, not the panel's below it.
    tw.simulate_click(&mut h.app, pt(140.0, 55.0));
    assert_eq!(menu.read(&h.app).picked, Some(1));
    assert_eq!(menu.read(&h.app).panel_clicks, 0);
    assert!(common::near(tw.pixel(150, 45), RED));
}

struct Tipped;

impl Render for Tipped {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(WHITE)
            .font_family("Brulion Inter")
            .child(
                div()
                    .id("save")
                    .w(40.0)
                    .h(30.0)
                    .bg(RED)
                    .tooltip("Zapisz notatkę (Ctrl+S)"),
            )
    }
}

#[test]
fn a_tooltip_after_the_pointer_rests() {
    let mut h = Harness::new();
    let v = h.app.new_entity(|_| Tipped);
    let tw = h.open(&v, 300.0, 120.0);
    let dark = |tw: &TestWindow| {
        (0..300).any(|x| (40..80).any(|y| tw.pixel(x, y).r < 60 && tw.pixel(x, y).g < 60))
    };
    assert!(!dark(&tw));
    tw.simulate_mouse_move(&mut h.app, pt(20.0, 15.0), None);
    tw.advance(&mut h.app, ms(300));
    assert!(!dark(&tw));
    tw.advance(&mut h.app, ms(300));
    assert!(dark(&tw), "the tooltip's bubble below the pointer");
    h.with_window(&tw, |w, _| w.set_accessibility_enabled(true));
    let tree = h.window(&tw).accessibility_tree();
    assert!(
        tree.nodes().iter().all(|n| !n.name.contains("Zapisz")),
        "the bubble is no node"
    );
    // The pointer leaves: gone.
    tw.simulate_mouse_move(&mut h.app, pt(200.0, 100.0), None);
    assert!(!dark(&tw));
    // A press hides it too, and no timer is left.
    tw.simulate_mouse_move(&mut h.app, pt(20.0, 15.0), None);
    tw.simulate_mouse_down(
        &mut h.app,
        pt(20.0, 15.0),
        MouseButton::Left,
        Modifiers::NONE,
        1,
    );
    tw.advance(&mut h.app, ms(600));
    assert!(!dark(&tw));
}
