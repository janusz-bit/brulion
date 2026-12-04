//! tst_atrament_touch's cases in Rust: the velocity tracker and Android's fling curve, the slop,
//! the content following the finger, the fling's distance and deceleration, a finger stopping it,
//! edges, reduced motion, the platform's limits, taps and long presses, a sideways drag, nested
//! containers, a mouse that does not scroll, a pen that does, a cancelled touch.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use atrament_base::{Point, pt};
use atrament_scene::Background;
use atrament_ui::list::uniform_list;
use atrament_ui::platform::Platform;
use atrament_ui::platform::{Appearance, FlingLimits};
use atrament_ui::testplatform::{TestWindow, ms};
use atrament_ui::textinput::{TextInput, TextInputOptions};
use atrament_ui::*;
use common::{BLUE, GREEN, Harness, RED};

fn is_green(p: atrament_base::Pixel) -> bool {
    p.g > 200 && p.r < 60 && p.b < 60
}

fn any_green(tw: &TestWindow) -> bool {
    let img = tw.image();
    (0..img.height)
        .step_by(5)
        .any(|y| (0..img.width).step_by(5).any(|x| is_green(tw.pixel(x, y))))
}

/// 200 rows of 50 px in a 300 px scroll view; a row shows green while pressed and counts clicks.
#[derive(Default)]
struct Rows {
    clicks: u32,
    last_clicked: Option<usize>,
    scroll: ScrollHandle,
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<Div> = (0..200)
            .map(|i| {
                div()
                    .id(ElementId::indexed("row", i as u64))
                    .h(50.0)
                    .flex_shrink_0()
                    .bg(if i % 2 == 1 { RED } else { BLUE })
                    .active(|s| s.background = Some(Background::solid(GREEN)))
                    .on_click(cx.listener(move |r: &mut Rows, _: &ClickEvent, _, _| {
                        r.clicks += 1;
                        r.last_clicked = Some(i);
                    }))
            })
            .collect();
        div()
            .id("scroller")
            .size_full()
            .flex_col()
            .overflow_y_scroll()
            .hide_scrollbar()
            .track_scroll(&self.scroll)
            .children(rows)
    }
}

/// Rows of 50 px in a scroll view; every third row takes a long press.
#[derive(Default)]
struct HeldRows {
    clicks: u32,
    long_pressed: Option<usize>,
    at: Point,
    scroll: ScrollHandle,
}

impl Render for HeldRows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<Div> = (0..60)
            .map(|i| {
                let row = div()
                    .id(ElementId::indexed("row", i as u64))
                    .h(50.0)
                    .flex_shrink_0()
                    .bg(if i % 2 == 1 { RED } else { BLUE })
                    .on_click(cx.listener(|r: &mut HeldRows, _: &ClickEvent, _, _| r.clicks += 1));
                if i % 3 == 0 {
                    row.on_long_press(cx.listener(move |r: &mut HeldRows, p: &Point, _, _| {
                        r.long_pressed = Some(i);
                        r.at = *p;
                    }))
                } else {
                    row
                }
            })
            .collect();
        div()
            .id("scroller")
            .size_full()
            .flex_col()
            .overflow_y_scroll()
            .hide_scrollbar()
            .track_scroll(&self.scroll)
            .children(rows)
    }
}

/// A page (scrolling) with a header, an inner list (scrolling) and a footer: 100 + 200 + 400 px.
#[derive(Default)]
struct Nested {
    page: ScrollHandle,
    list: ScrollHandle,
}

impl Render for Nested {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("page")
            .size_full()
            .flex_col()
            .overflow_y_scroll()
            .hide_scrollbar()
            .track_scroll(&self.page)
            .child(div().h(100.0).flex_shrink_0().bg(RED))
            .child(
                uniform_list("inner", 50, |i, _, _| {
                    div()
                        .h(20.0)
                        .bg(if i % 2 == 1 { BLUE } else { RED })
                        .into_any()
                })
                .item_height(20.0)
                .h(200.0)
                .flex_shrink_0()
                .track_scroll(&self.list),
            )
            .child(div().h(400.0).flex_shrink_0().bg(BLUE))
    }
}

fn rows(h: &mut Harness) -> (Entity<Rows>, TestWindow) {
    let v = h.app.new_entity(|_| Rows::default());
    let tw = h.open(&v, 200.0, 300.0);
    (v, tw)
}

#[test]
fn velocity_tracker() {
    let mut v = VelocityTracker::default();
    assert_eq!(v.velocity(), Point::default());
    // Even motion: 25 px every 10 ms, upwards — 2500 px/s exactly.
    for i in 0..=8 {
        v.add(i as f64 * 0.010, pt(100.0, 280.0 - 25.0 * i as f32));
    }
    assert!((v.velocity().y + 2500.0).abs() < 1.0);
    assert!(v.velocity().x.abs() < 0.01);
    assert!((v.velocity_at_release(0.085).y + 2500.0).abs() < 1.0);
    assert_eq!(v.velocity_at_release(0.130), Point::default());
    let mut slowing = VelocityTracker::default();
    for i in 0..=10 {
        let t = i as f64 * 0.008;
        slowing.add(t, pt((1000.0 * t - 2000.0 * t * t) as f32, 0.0));
    }
    let expected = 1000.0 - 4000.0 * 0.080;
    assert!(
        (slowing.velocity().x - expected).abs() < 2.0,
        "{}",
        slowing.velocity().x
    );
    let mut paused = VelocityTracker::default();
    paused.add(0.000, pt(0.0, 0.0));
    paused.add(0.010, pt(0.0, 500.0));
    paused.add(0.200, pt(0.0, 500.0));
    paused.add(0.210, pt(0.0, 510.0));
    paused.add(0.220, pt(0.0, 520.0));
    assert!((paused.velocity().y - 1000.0).abs() < 1.0);
}

#[test]
fn fling_curve() {
    let d = FlingLimits::default();
    let c = FlingCurve::new(2500.0, d);
    assert!((c.distance() - 953.8).abs() < 2.0, "{}", c.distance());
    assert!((c.duration() - 1.090).abs() < 0.01, "{}", c.duration());
    assert!((c.velocity_at(0.0) - 2500.0).abs() < 1.0);
    assert!((c.velocity_at(0.001) - 2500.0).abs() < 40.0);
    let (mut last, mut last_v) = (0.0, 2600.0);
    let mut t = 0.0;
    while t <= c.duration() + 0.05 {
        let (p, v) = (c.position_at(t), c.velocity_at(t));
        assert!(p >= last);
        assert!(v <= last_v + 0.5);
        last = p;
        last_v = v;
        t += 0.016;
    }
    assert_eq!(c.position_at(c.duration()), c.distance());
    assert_eq!(c.velocity_at(c.duration()), 0.0);
    assert!(FlingCurve::new(5000.0, d).distance() > 2.5 * c.distance());
    assert_eq!(FlingCurve::new(-2500.0, d).distance(), -c.distance());
    assert!(FlingCurve::new(30.0, d).is_empty());
    assert_eq!(
        FlingCurve::new(20000.0, d).distance(),
        FlingCurve::new(8000.0, d).distance()
    );
    let narrow = FlingLimits {
        min_velocity: 1000.0,
        max_velocity: 2000.0,
    };
    assert!(FlingCurve::new(999.0, narrow).is_empty());
    assert!(!FlingCurve::new(1000.0, narrow).is_empty());
    assert!(!FlingCurve::new(-1000.0, narrow).is_empty());
    assert_eq!(
        FlingCurve::new(1500.0, narrow).distance(),
        FlingCurve::new(1500.0, d).distance()
    );
    assert_eq!(
        FlingCurve::new(2500.0, narrow).distance(),
        FlingCurve::new(2000.0, d).distance()
    );
    assert_eq!(FlingCurve::new(-2500.0, narrow).velocity_at(0.0), -2000.0);
    assert!(
        !FlingCurve::new(
            30.0,
            FlingLimits {
                min_velocity: 20.0,
                max_velocity: 8000.0
            }
        )
        .is_empty()
    );
}

#[test]
fn slop_then_follows_the_finger() {
    let mut h = Harness::new();
    let (rows, tw) = rows(&mut h);
    let scroll = rows.read(&h.app).scroll.clone();
    let app = &mut h.app;
    let touch = PointerKind::Touch;
    tw.simulate_touch_down(app, pt(100.0, 250.0), touch);
    tw.advance(app, ms(16));
    tw.simulate_touch_move(app, pt(100.0, 245.0), touch);
    assert_eq!(scroll.offset().y, 0.0);
    assert!(!app.window(tw.id).unwrap().touch_scrolling());
    tw.advance(app, ms(16));
    tw.simulate_touch_move(app, pt(100.0, 240.0), touch);
    assert!(app.window(tw.id).unwrap().touch_scrolling());
    assert_eq!(scroll.offset().y, 2.0);
    tw.advance(app, ms(16));
    tw.simulate_touch_move(app, pt(100.0, 200.0), touch);
    assert_eq!(scroll.offset().y, 42.0);
    tw.advance(app, ms(16));
    tw.simulate_touch_move(app, pt(100.0, 220.0), touch);
    assert_eq!(scroll.offset().y, 22.0);
    assert!(tw.pixel(100, 20).b > 200);
    assert!(tw.pixel(100, 32).r > 200);
    tw.advance(app, ms(100));
    tw.simulate_touch_up(app, pt(100.0, 220.0), touch);
    assert!(!app.window(tw.id).unwrap().flinging());
    assert!(app.window(tw.id).unwrap().touch_scrolled());
    tw.advance(app, ms(1000));
    assert_eq!(scroll.offset().y, 22.0);
    assert_eq!(rows.read(app).clicks, 0);
}

#[test]
fn fling_distance_and_deceleration() {
    let mut h = Harness::new();
    let (rows, tw) = rows(&mut h);
    let scroll = rows.read(&h.app).scroll.clone();
    let traces = Rc::new(RefCell::new(Vec::new()));
    let t = traces.clone();
    h.app.update_window(tw.id, move |w, _| {
        w.set_touch_trace(move |x| t.borrow_mut().push(*x))
    });
    let app = &mut h.app;
    tw.simulate_touch_drag(app, pt(100.0, 280.0), pt(100.0, 80.0), ms(80), 8, true);
    assert!(app.window(tw.id).unwrap().flinging());
    let released = scroll.offset().y;
    assert_eq!(released, 192.0);
    let curve = FlingCurve::new(2500.0, FlingLimits::default());
    let mut steps = Vec::new();
    let mut last = released;
    for _ in 0..200 {
        if !app.window(tw.id).unwrap().flinging() {
            break;
        }
        tw.advance(app, ms(16));
        steps.push(scroll.offset().y - last);
        last = scroll.offset().y;
    }
    assert!(!app.window(tw.id).unwrap().flinging());
    assert_eq!(tw.platform().pending_timers(), 0);
    assert!(!tw.animation_frame_requested());
    assert!(((scroll.offset().y - released) - curve.distance()).abs() < 2.0);
    let frames = curve.duration() / 0.016;
    assert!(
        (steps.len() as f64 - frames).abs() <= 2.0,
        "{}",
        steps.len()
    );
    assert!((steps[0] - 40.0).abs() < 3.0, "{}", steps[0]);
    for i in 1..steps.len() {
        assert!(steps[i] <= steps[i - 1] + 0.01, "{i}");
    }
    assert!(steps[steps.len() / 2] < steps[0] / 3.0);
    assert_eq!(rows.read(app).clicks, 0);
    let traces = traces.borrow();
    assert_eq!(traces.len(), 3);
    assert_eq!(traces[0].kind, TouchTraceKind::Scroll);
    assert_eq!(traces[1].kind, TouchTraceKind::Release);
    assert!((traces[1].velocity.y + 2500.0).abs() < 1.0);
    assert!((traces[1].distance.y - curve.distance()).abs() < 1.0);
    assert_eq!(traces[2].kind, TouchTraceKind::FlingEnd);
    assert_eq!(traces[2].frames as usize, steps.len());
    assert_eq!(traces[2].offset.y, scroll.offset().y);
}

#[test]
fn touch_stops_a_fling() {
    let mut h = Harness::new();
    let (rows, tw) = rows(&mut h);
    let scroll = rows.read(&h.app).scroll.clone();
    let app = &mut h.app;
    let touch = PointerKind::Touch;
    tw.simulate_touch_drag(app, pt(100.0, 280.0), pt(100.0, 80.0), ms(80), 8, true);
    tw.advance(app, ms(160));
    assert!(app.window(tw.id).unwrap().flinging());
    tw.simulate_touch_down(app, pt(100.0, 150.0), touch);
    assert!(!app.window(tw.id).unwrap().flinging());
    let caught = scroll.offset().y;
    tw.advance(app, ms(300));
    assert_eq!(scroll.offset().y, caught);
    tw.simulate_touch_up(app, pt(100.0, 150.0), touch);
    assert_eq!(rows.read(app).clicks, 0);
    assert!(!any_green(&tw));
    tw.simulate_touch_drag(app, pt(100.0, 280.0), pt(100.0, 80.0), ms(80), 8, true);
    tw.advance(app, ms(100));
    tw.simulate_touch_down(app, pt(100.0, 150.0), touch);
    let held = scroll.offset().y;
    tw.advance(app, ms(16));
    tw.simulate_touch_move(app, pt(100.0, 146.0), touch);
    assert_eq!(scroll.offset().y, held + 4.0);
    tw.advance(app, ms(100));
    tw.simulate_touch_up(app, pt(100.0, 146.0), touch);
    assert_eq!(rows.read(app).clicks, 0);
    tw.simulate_touch_drag(app, pt(100.0, 280.0), pt(100.0, 80.0), ms(80), 8, true);
    tw.advance(app, ms(50));
    assert!(app.window(tw.id).unwrap().flinging());
    tw.simulate_mouse_down(app, pt(10.0, 10.0), MouseButton::Left, Modifiers::NONE, 1);
    assert!(!app.window(tw.id).unwrap().flinging());
    tw.simulate_mouse_up(app, pt(10.0, 10.0), MouseButton::Left, Modifiers::NONE, 1);
}

#[test]
fn edge_stops_a_fling() {
    let mut h = Harness::new();
    let (rows, tw) = rows(&mut h);
    let scroll = rows.read(&h.app).scroll.clone();
    scroll.shared().borrow_mut().offset = pt(0.0, 9300.0);
    h.with_window(&tw, |w, _| w.refresh());
    let app = &mut h.app;
    tw.simulate_touch_drag(app, pt(100.0, 280.0), pt(100.0, 30.0), ms(50), 5, true);
    assert!(app.window(tw.id).unwrap().flinging());
    tw.advance(app, ms(400));
    assert_eq!(scroll.offset().y, 9700.0);
    assert!(!app.window(tw.id).unwrap().flinging());
    scroll.shared().borrow_mut().offset = pt(0.0, 300.0);
    h.with_window(&tw, |w, _| w.refresh());
    let app = &mut h.app;
    tw.simulate_touch_drag(app, pt(100.0, 30.0), pt(100.0, 280.0), ms(50), 5, true);
    tw.advance(app, ms(400));
    assert_eq!(scroll.offset().y, 0.0);
    assert!(!app.window(tw.id).unwrap().flinging());
}

#[test]
fn reduced_motion_ends_the_fling() {
    let mut h = Harness::new();
    let (rows, tw) = rows(&mut h);
    let scroll = rows.read(&h.app).scroll.clone();
    let reduced = Appearance {
        reduced_motion: true,
        ..Default::default()
    };
    let app = &mut h.app;
    let d = FlingCurve::new(2500.0, FlingLimits::default()).distance();
    tw.set_appearance(app, reduced);
    tw.simulate_touch_drag(app, pt(100.0, 280.0), pt(100.0, 80.0), ms(80), 8, true);
    assert!(!app.window(tw.id).unwrap().flinging());
    assert!(!tw.animation_frame_requested());
    assert!(
        ((scroll.offset().y - 192.0) - d).abs() < 2.0,
        "{}",
        scroll.offset().y
    );
    let landed = scroll.offset().y;
    tw.advance(app, ms(1000));
    assert_eq!(scroll.offset().y, landed);
    tw.set_appearance(app, Appearance::default());
    tw.simulate_touch_drag(app, pt(100.0, 280.0), pt(100.0, 80.0), ms(80), 8, true);
    tw.advance(app, ms(100));
    assert!(app.window(tw.id).unwrap().flinging());
    tw.set_appearance(app, reduced);
    assert!(!app.window(tw.id).unwrap().flinging());
    assert!(
        (scroll.offset().y - (landed + 192.0 + d)).abs() < 2.0,
        "{}",
        scroll.offset().y
    );
}

#[test]
fn fling_limits_from_the_platform() {
    let mut h = Harness::new();
    let (rows, tw) = rows(&mut h);
    let scroll = rows.read(&h.app).scroll.clone();
    h.platform.set_fling_limits(FlingLimits {
        min_velocity: 3000.0,
        max_velocity: 4000.0,
    });
    let app = &mut h.app;
    tw.simulate_touch_drag(app, pt(100.0, 280.0), pt(100.0, 80.0), ms(80), 8, true);
    assert!(!app.window(tw.id).unwrap().flinging());
    assert_eq!(scroll.offset().y, 192.0);
    tw.simulate_touch_drag(app, pt(100.0, 280.0), pt(100.0, 80.0), ms(32), 8, true);
    assert!(app.window(tw.id).unwrap().flinging());
    let released = scroll.offset().y;
    tw.advance(app, ms(3000));
    assert!(!app.window(tw.id).unwrap().flinging());
    let d = FlingCurve::new(4000.0, FlingLimits::default()).distance();
    assert!(((scroll.offset().y - released) - d).abs() < 2.0);
}

#[test]
fn scroll_is_no_click() {
    let mut h = Harness::new();
    let (rows, tw) = rows(&mut h);
    let app = &mut h.app;
    let touch = PointerKind::Touch;
    tw.simulate_touch_down(app, pt(100.0, 125.0), touch);
    tw.advance(app, ms(150));
    assert!(is_green(tw.pixel(100, 125)));
    tw.simulate_touch_move(app, pt(100.0, 100.0), touch);
    assert!(app.window(tw.id).unwrap().touch_scrolling());
    assert!(!any_green(&tw));
    tw.advance(app, ms(16));
    tw.simulate_touch_move(app, pt(100.0, 60.0), touch);
    tw.advance(app, ms(100));
    tw.simulate_touch_move(app, pt(100.0, 125.0), touch);
    tw.advance(app, ms(100));
    tw.simulate_touch_up(app, pt(100.0, 125.0), touch);
    assert_eq!(rows.read(app).clicks, 0);
    assert!(!any_green(&tw));
    tw.simulate_touch_drag(app, pt(100.0, 200.0), pt(100.0, 150.0), ms(40), 4, false);
    assert!(!any_green(&tw));
    tw.advance(app, ms(100));
    tw.simulate_touch_up(app, pt(100.0, 150.0), touch);
    assert_eq!(rows.read(app).clicks, 0);
}

#[test]
fn taps_click() {
    let mut h = Harness::new();
    let (rows, tw) = rows(&mut h);
    let app = &mut h.app;
    let touch = PointerKind::Touch;
    tw.simulate_tap(app, pt(100.0, 125.0));
    assert_eq!(rows.read(app).clicks, 1);
    assert_eq!(rows.read(app).last_clicked, Some(2));
    assert!(!app.window(tw.id).unwrap().touch_scrolled());
    tw.simulate_touch_down(app, pt(100.0, 175.0), touch);
    tw.advance(app, ms(16));
    tw.simulate_touch_move(app, pt(103.0, 170.0), touch);
    tw.simulate_touch_up(app, pt(103.0, 170.0), touch);
    assert_eq!(rows.read(app).clicks, 2);
    assert_eq!(rows.read(app).last_clicked, Some(3));
    tw.simulate_touch_down(app, pt(100.0, 225.0), touch);
    tw.advance(app, ms(300));
    assert!(is_green(tw.pixel(100, 225)));
    tw.simulate_touch_up(app, pt(100.0, 225.0), touch);
    assert_eq!(rows.read(app).clicks, 3);
    assert_eq!(rows.read(app).last_clicked, Some(4));
    assert!(!any_green(&tw));
    assert_eq!(rows.read(app).scroll.offset().y, 0.0);
}

#[test]
fn elements_long_press() {
    let mut h = Harness::new();
    let rows = h.app.new_entity(|_| HeldRows::default());
    let tw = h.open(&rows, 200.0, 300.0);
    let app = &mut h.app;
    let touch = PointerKind::Touch;
    tw.simulate_touch_down(app, pt(100.0, 160.0), touch);
    tw.advance(app, ms(500));
    assert_eq!(rows.read(app).long_pressed, Some(3));
    assert_eq!(rows.read(app).at.y, 160.0);
    tw.simulate_touch_move(app, pt(100.0, 60.0), touch);
    tw.simulate_touch_up(app, pt(100.0, 60.0), touch);
    tw.advance(app, ms(100));
    assert_eq!(rows.read(app).clicks, 0);
    assert_eq!(rows.read(app).scroll.offset().y, 0.0);
    tw.simulate_touch_down(app, pt(100.0, 75.0), touch);
    tw.advance(app, ms(500));
    tw.simulate_touch_up(app, pt(100.0, 75.0), touch);
    assert_eq!(rows.read(app).clicks, 1);
    assert_eq!(rows.read(app).long_pressed, Some(3));
    tw.simulate_tap(app, pt(100.0, 10.0));
    assert_eq!(rows.read(app).clicks, 2);
    assert_eq!(rows.read(app).long_pressed, Some(3));
    tw.simulate_touch_drag(app, pt(100.0, 250.0), pt(100.0, 100.0), ms(80), 8, true);
    tw.advance(app, ms(600));
    assert_eq!(rows.read(app).long_pressed, Some(3));
    assert!(rows.read(app).scroll.offset().y > 50.0);
}

#[test]
fn sideways_drag_is_the_elements() {
    let mut h = Harness::new();
    let (rows, tw) = rows(&mut h);
    let app = &mut h.app;
    let touch = PointerKind::Touch;
    tw.simulate_touch_drag(app, pt(60.0, 125.0), pt(120.0, 130.0), ms(100), 5, false);
    assert!(!app.window(tw.id).unwrap().touch_scrolling());
    assert!(is_green(tw.pixel(100, 125)));
    tw.advance(app, ms(16));
    tw.simulate_touch_move(app, pt(120.0, 60.0), touch);
    assert_eq!(rows.read(app).scroll.offset().y, 0.0);
    tw.simulate_touch_move(app, pt(120.0, 130.0), touch);
    tw.simulate_touch_up(app, pt(120.0, 130.0), touch);
    assert_eq!(rows.read(app).clicks, 1);
    assert_eq!(rows.read(app).last_clicked, Some(2));
}

#[test]
fn nested_containers() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|_| Nested::default());
    let tw = h.open(&view, 200.0, 300.0);
    let (page, list) = (
        view.read(&h.app).page.clone(),
        view.read(&h.app).list.clone(),
    );
    let drag = |h: &mut Harness, from: Point, to: Point| {
        tw.simulate_touch_drag(&mut h.app, from, to, ms(100), 5, false);
        tw.advance(&mut h.app, ms(100));
        tw.simulate_touch_up(&mut h.app, to, PointerKind::Touch);
    };
    drag(&mut h, pt(100.0, 250.0), pt(100.0, 150.0));
    assert_eq!(list.offset().y, 92.0);
    assert_eq!(page.offset().y, 0.0);
    drag(&mut h, pt(100.0, 80.0), pt(100.0, 50.0));
    assert_eq!(page.offset().y, 22.0);
    assert_eq!(list.offset().y, 92.0);
    drag(&mut h, pt(100.0, 50.0), pt(100.0, 90.0));
    assert_eq!(page.offset().y, 0.0);
    list.shared().borrow_mut().offset = pt(0.0, 800.0);
    h.with_window(&tw, |w, _| w.refresh());
    drag(&mut h, pt(100.0, 250.0), pt(100.0, 150.0));
    assert_eq!(page.offset().y, 92.0);
    assert_eq!(list.offset().y, 800.0);
    drag(&mut h, pt(100.0, 120.0), pt(100.0, 170.0));
    assert_eq!(list.offset().y, 758.0);
    assert_eq!(page.offset().y, 92.0);
    list.shared().borrow_mut().offset = pt(0.0, 20.0);
    h.with_window(&tw, |w, _| w.refresh());
    drag(&mut h, pt(100.0, 60.0), pt(100.0, 200.0));
    assert_eq!(list.offset().y, 0.0);
    assert_eq!(page.offset().y, 92.0);
    drag(&mut h, pt(100.0, 60.0), pt(100.0, 100.0));
    assert_eq!(page.offset().y, 60.0);
}

#[test]
fn mouse_does_not_scroll() {
    let mut h = Harness::new();
    let (rows, tw) = rows(&mut h);
    let app = &mut h.app;
    let (l, n) = (MouseButton::Left, Modifiers::NONE);
    tw.simulate_mouse_move(app, pt(100.0, 250.0), None);
    tw.simulate_mouse_down(app, pt(100.0, 250.0), l, n, 1);
    tw.simulate_mouse_move(app, pt(100.0, 200.0), Some(l));
    tw.simulate_mouse_move(app, pt(100.0, 50.0), Some(l));
    tw.simulate_mouse_up(app, pt(100.0, 50.0), l, n, 1);
    assert_eq!(rows.read(app).scroll.offset().y, 0.0);
    assert!(!app.window(tw.id).unwrap().flinging());
    tw.simulate_scroll(app, pt(100.0, 100.0), pt(0.0, 60.0), n);
    assert_eq!(rows.read(app).scroll.offset().y, 60.0);
}

#[test]
fn pen_scrolls() {
    let mut h = Harness::new();
    let (rows, tw) = rows(&mut h);
    let app = &mut h.app;
    tw.simulate_touch_down(app, pt(100.0, 250.0), PointerKind::Pen);
    tw.advance(app, ms(16));
    tw.simulate_touch_move(app, pt(100.0, 200.0), PointerKind::Pen);
    assert_eq!(rows.read(app).scroll.offset().y, 42.0);
    tw.advance(app, ms(100));
    tw.simulate_touch_up(app, pt(100.0, 200.0), PointerKind::Pen);
    assert_eq!(rows.read(app).clicks, 0);
    let hover = |pointer| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position: pt(100.0, 100.0),
            pointer,
            ..Default::default()
        })
    };
    assert!(tw.simulate_input(app, hover(PointerKind::Pen)));
    assert!(!tw.simulate_input(app, hover(PointerKind::Touch)));
}

#[test]
fn cancelled_touch() {
    let mut h = Harness::new();
    let (rows, tw) = rows(&mut h);
    let app = &mut h.app;
    tw.simulate_touch_down(app, pt(100.0, 125.0), PointerKind::Touch);
    tw.advance(app, ms(150));
    assert!(is_green(tw.pixel(100, 125)));
    tw.simulate_touch_cancel(app, pt(100.0, 125.0));
    assert!(!any_green(&tw));
    assert_eq!(rows.read(app).clicks, 0);
    tw.simulate_touch_drag(app, pt(100.0, 280.0), pt(100.0, 80.0), ms(80), 8, false);
    tw.simulate_touch_cancel(app, pt(100.0, 80.0));
    assert!(!app.window(tw.id).unwrap().flinging());
    assert!(!app.window(tw.id).unwrap().touch_scrolling());
    tw.simulate_tap(app, pt(100.0, 125.0));
    assert_eq!(rows.read(app).clicks, 1);
}

#[test]
fn pinch_reaches_the_element_and_ends_a_fling() {
    #[derive(Default)]
    struct Pinchable {
        scales: Vec<f32>,
        scroll: ScrollHandle,
    }
    impl Render for Pinchable {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("page")
                .size_full()
                .flex_col()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .on_pinch(
                    cx.listener(|p: &mut Pinchable, e: &PinchEvent, _, _| p.scales.push(e.scale)),
                )
                .children((0..100).map(|i| {
                    div()
                        .h(50.0)
                        .flex_shrink_0()
                        .bg(if i % 2 == 1 { RED } else { BLUE })
                }))
        }
    }
    let mut h = Harness::new();
    let v = h.app.new_entity(|_| Pinchable::default());
    let tw = h.open(&v, 200.0, 300.0);
    let app = &mut h.app;
    tw.simulate_touch_drag(app, pt(100.0, 280.0), pt(100.0, 80.0), ms(80), 8, true);
    assert!(app.window(tw.id).unwrap().flinging());
    tw.simulate_pinch(
        app,
        pt(100.0, 150.0),
        1.25,
        TouchPhase::Started,
        PointerKind::Touch,
    );
    assert!(!app.window(tw.id).unwrap().flinging());
    assert_eq!(v.read(app).scales, [1.25]);
}

/// A page with a field 60 px down (30 px tall) and 1000 px below it.
struct Form {
    field: Entity<TextInput>,
    scroll: ScrollHandle,
}

impl Form {
    fn new(cx: &mut Context<Form>) -> Form {
        Form {
            field: cx.new_entity(|cx| {
                TextInput::new(
                    cx,
                    TextInputOptions {
                        placeholder: "Notatka".into(),
                        text: "Zażółć gęślą jaźń".into(),
                        ..Default::default()
                    },
                )
            }),
            scroll: ScrollHandle::new(),
        }
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("page")
            .size_full()
            .flex_col()
            .overflow_y_scroll()
            .hide_scrollbar()
            .track_scroll(&self.scroll)
            .text_size(16.0)
            .child(div().h(60.0).flex_shrink_0())
            .child(
                div()
                    .h(30.0)
                    .flex_shrink_0()
                    .px(10.0)
                    .child(self.field.clone()),
            )
            .child(div().h(1000.0).flex_shrink_0())
    }
}

fn form(h: &mut Harness) -> (Entity<Form>, Entity<TextInput>, TestWindow) {
    let v = h.app.new_entity(Form::new);
    let tw = h.open(&v, 200.0, 300.0);
    let field = v.read(&h.app).field.clone();
    (v, field, tw)
}

fn focused(h: &Harness, tw: &TestWindow, field: &Entity<TextInput>) -> bool {
    field.read(&h.app).focus_handle().is_focused(h.window(tw))
}

/// A finger held on a field: the press reaches it after the tap timeout (the focus, the caret),
/// the input method's selection stays while the finger moves on; held as long below the field,
/// the finger still scrolls.
#[test]
fn long_press_in_field_selects() {
    let mut h = Harness::new();
    let (v, field, tw) = form(&mut h);
    let offset = |h: &Harness| v.read(&h.app).scroll.offset().y;
    // "Zażółć" (UTF-16 0..6).
    let word = Selection {
        anchor: 0,
        focus: "Zażółć".len(),
    };
    tw.simulate_touch_down(&mut h.app, pt(30.0, 75.0), PointerKind::Touch);
    tw.advance(&mut h.app, ms(500));
    assert!(focused(&h, &tw, &field));
    assert!(h.window(&tw).input_handler().is_some());
    h.with_window(&tw, |w, cx| {
        w.input_handler()
            .unwrap()
            .borrow_mut()
            .set_selection(word, w, cx)
    });
    // The finger moving on scrolls nothing (the selection and its handles stay where they are).
    tw.simulate_touch_move(&mut h.app, pt(30.0, 40.0), PointerKind::Touch);
    tw.advance(&mut h.app, ms(16));
    tw.simulate_touch_move(&mut h.app, pt(30.0, 10.0), PointerKind::Touch);
    assert_eq!(offset(&h), 0.0);
    assert!(!h.window(&tw).touch_scrolling());
    assert_eq!(field.read(&h.app).selection(), word);
    tw.simulate_touch_up(&mut h.app, pt(30.0, 10.0), PointerKind::Touch);
    assert_eq!(field.read(&h.app).selection(), word);
    assert!(!h.window(&tw).flinging());
    // Held as long on the page below the field, the finger still scrolls.
    tw.simulate_touch_down(&mut h.app, pt(100.0, 250.0), PointerKind::Touch);
    tw.advance(&mut h.app, ms(500));
    tw.simulate_touch_move(&mut h.app, pt(100.0, 150.0), PointerKind::Touch);
    assert_eq!(offset(&h), 92.0);
    tw.advance(&mut h.app, ms(100));
    tw.simulate_touch_up(&mut h.app, pt(100.0, 150.0), PointerKind::Touch);
    assert_eq!(field.read(&h.app).selection(), word);
}

/// A scroll that starts on a field neither focuses it (no keyboard opens) nor moves its caret; a
/// tap on it does focus it.
#[test]
fn drag_over_field_does_not_focus_it() {
    let mut h = Harness::new();
    let (v, field, tw) = form(&mut h);
    let before = field.read(&h.app).selection();
    tw.simulate_touch_drag(&mut h.app, pt(30.0, 75.0), pt(30.0, 25.0), ms(60), 4, false);
    tw.advance(&mut h.app, ms(100));
    tw.simulate_touch_up(&mut h.app, pt(30.0, 25.0), PointerKind::Touch);
    assert_eq!(v.read(&h.app).scroll.offset().y, 42.0);
    assert!(!focused(&h, &tw, &field));
    assert!(h.window(&tw).input_handler().is_none());
    assert_eq!(field.read(&h.app).selection(), before);
    // A tap on it does (the field is at 60 − 42 now).
    tw.simulate_tap(&mut h.app, pt(30.0, 33.0));
    assert!(focused(&h, &tw, &field));
    assert!(h.window(&tw).input_handler().is_some());
}

/// A list of 30 rows of 40 px, a field in each.
struct FieldList {
    fields: Rc<Vec<Entity<TextInput>>>,
    scroll: ScrollHandle,
}

impl Render for FieldList {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let fields = self.fields.clone();
        div().size_full().flex_col().text_size(16.0).child(
            uniform_list("fields", fields.len(), move |i, _, _| {
                div()
                    .h(40.0)
                    .px(10.0)
                    .py(10.0)
                    .child(fields[i].clone())
                    .into_any()
            })
            .item_height(40.0)
            .flex_1()
            .track_scroll(&self.scroll),
        )
    }
}

/// A uniform list keeps its focused row: shown again when an on-screen keyboard leaves too little
/// room, kept (unseen) while scrolled away by hand, shown when the caret moves; not kept once the
/// focus is elsewhere.
#[test]
fn uniform_list_reveals_focused_field() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|cx| FieldList {
        fields: Rc::new(
            (0..30)
                .map(|_| {
                    cx.new_entity(|cx| {
                        TextInput::new(
                            cx,
                            TextInputOptions {
                                placeholder: "…".into(),
                                text: "Wiersz z polem".into(),
                                ..Default::default()
                            },
                        )
                    })
                })
                .collect(),
        ),
        scroll: ScrollHandle::new(),
    });
    let tw = h.open(&view, 200.0, 300.0);
    let offset = |h: &Harness| view.read(&h.app).scroll.offset().y;
    let field = view.read(&h.app).fields[6].clone();
    // The field in row 6 (240–280) takes the focus.
    tw.simulate_tap(&mut h.app, pt(30.0, 260.0));
    assert!(focused(&h, &tw, &field));
    assert_eq!(offset(&h), 0.0);
    // An on-screen keyboard leaves 120 px: the row is out of view (and past the rows the list
    // draws), the list keeps it and scrolls its caret into view.
    tw.resize(&mut h.app, atrament_base::size(200.0, 120.0));
    assert!(offset(&h) >= 120.0, "{}", offset(&h));
    assert!(h.window(&tw).input_handler().is_some());
    let caret = h
        .with_window(&tw, |w, cx| {
            w.input_handler()
                .unwrap()
                .borrow_mut()
                .bounds_for_range(atrament_base::TextRange::new(0, 0), cx)
        })
        .expect("the caret's bounds");
    assert!(caret.top() >= 0.0 && caret.bottom() <= 120.0, "{caret:?}");
    // Scrolled far away by hand, it stays focused and connected to the input method (its row
    // kept, unseen), until the caret moves: then it is shown again.
    tw.simulate_scroll(&mut h.app, pt(100.0, 60.0), pt(0.0, 600.0), Modifiers::NONE);
    let away = offset(&h);
    assert!(away > 600.0, "{away}");
    assert!(h.window(&tw).input_handler().is_some());
    assert_eq!(offset(&h), away);
    tw.simulate_typing(&mut h.app, "ż");
    // (UTF-16 15 code units: 16 bytes.)
    assert_eq!(field.read(&h.app).text().chars().count(), 15);
    assert_eq!(field.read(&h.app).text().len(), 16);
    assert!(offset(&h) >= 120.0 && offset(&h) <= 280.0, "{}", offset(&h));
    // The focus elsewhere: the row is not kept any more.
    h.with_window(&tw, |w, _| w.blur());
    assert!(h.window(&tw).input_handler().is_none());
}

/// A press something over the window has (a hosted item: `MouseDownEvent::scroll_only`): the
/// gesture follows it, and its drag scrolls, but no element ever gets it.
#[test]
fn scroll_only_press() {
    let press_only = |tw: &TestWindow, app: &mut App, p: Point| {
        tw.simulate_input(
            app,
            PlatformInput::MouseDown(MouseDownEvent {
                position: p,
                pointer: PointerKind::Touch,
                scroll_only: true,
                time: tw.platform().now(),
                ..Default::default()
            }),
        )
    };
    let mut h = Harness::new();
    let (rows, tw) = rows(&mut h);
    let offset = |h: &Harness| rows.read(&h.app).scroll.offset().y;
    // Held, then lifted: no press look, no click — the tap is the item's.
    assert!(press_only(&tw, &mut h.app, pt(100.0, 125.0)));
    assert!(h.window(&tw).touch_active());
    tw.advance(&mut h.app, ms(500)); // past the tap timeout and the long press
    assert!(!any_green(&tw));
    tw.simulate_touch_up(&mut h.app, pt(100.0, 125.0), PointerKind::Touch);
    assert!(!h.window(&tw).touch_active());
    assert_eq!(rows.read(&h.app).clicks, 0);
    assert_eq!(offset(&h), 0.0);
    // A drag: past the slop it scrolls, 1:1, and a fling carries on.
    assert!(press_only(&tw, &mut h.app, pt(100.0, 250.0)));
    tw.simulate_touch_move(&mut h.app, pt(100.0, 245.0), PointerKind::Touch);
    assert!(!h.window(&tw).touch_scrolling());
    tw.simulate_touch_move(&mut h.app, pt(100.0, 200.0), PointerKind::Touch);
    assert!(h.window(&tw).touch_scrolling());
    assert_eq!(offset(&h), 50.0 - h.platform.touch_slop());
    tw.advance(&mut h.app, ms(100));
    tw.simulate_touch_move(&mut h.app, pt(100.0, 150.0), PointerKind::Touch);
    tw.simulate_touch_up(&mut h.app, pt(100.0, 150.0), PointerKind::Touch);
    assert!(h.window(&tw).touch_scrolled());
    assert_eq!(rows.read(&h.app).clicks, 0);
    tw.advance(&mut h.app, ms(1000));
    // A sideways drag nothing scrolls: the gesture lets it go (it is the item's drag).
    assert!(press_only(&tw, &mut h.app, pt(100.0, 150.0)));
    tw.simulate_touch_move(&mut h.app, pt(160.0, 152.0), PointerKind::Touch);
    assert!(!h.window(&tw).touch_active());
    tw.simulate_touch_up(&mut h.app, pt(160.0, 152.0), PointerKind::Touch);
    assert_eq!(rows.read(&h.app).clicks, 0);
    // A field under such a press is never focused by it, held or tapped.
    let mut still = Harness::new();
    let (_form, field, stw) = form(&mut still);
    press_only(&stw, &mut still.app, pt(30.0, 75.0));
    stw.advance(&mut still.app, ms(500));
    assert!(!focused(&still, &stw, &field));
    stw.simulate_touch_up(&mut still.app, pt(30.0, 75.0), PointerKind::Touch);
    assert!(!focused(&still, &stw, &field));
}

/// The gallery's long list (a list in a section that scrolls too) flung by a finger inside it:
/// the list scrolls and flies on after the release. Under the list, on the section that fits the
/// window: nothing scrolls, nothing flies.
#[test]
fn gallery_long_list_flings() {
    let mut h = Harness::new();
    let g = h.app.new_entity(atrament_ui::gallery::Gallery::new);
    g.update(&mut h.app, |v, _| v.section = 2);
    let tw = h.open(&g, 1100.0, 800.0);
    tw.simulate_touch_drag(
        &mut h.app,
        pt(600.0, 600.0),
        pt(600.0, 300.0),
        ms(48),
        6,
        true,
    );
    assert!(h.window(&tw).flinging());
    let mut frames = 0;
    while frames < 100 && h.window(&tw).flinging() {
        tw.advance(&mut h.app, ms(16));
        frames += 1;
    }
    assert!(frames > 5, "{frames}");
    tw.simulate_touch_drag(
        &mut h.app,
        pt(600.0, 660.0),
        pt(600.0, 360.0),
        ms(48),
        6,
        true,
    );
    assert!(!h.window(&tw).flinging());
}
