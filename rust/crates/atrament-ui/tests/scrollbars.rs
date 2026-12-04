//! tst_atrament_scrollbars' cases in Rust: a scroll view's thumbs painted where the offset puts
//! them, dragged with the left button (the content getting none of it), the wheel meanwhile, one
//! axis left alone, content that shrinks, a short track.

mod common;

use atrament_base::{Point, Rect, pt, rgb, rgba};
use atrament_scene::{Primitive, Quad};
use atrament_ui::testplatform::TestWindow;
use atrament_ui::*;
use common::{Harness, WHITE};

const THUMB: atrament_base::Color = rgba(0x8080808c);
const CONTENT: atrament_base::Color = rgb(0x3366cc);

struct View {
    scroll: ScrollHandle,
    w: f32,
    h: f32,
    content_w: f32,
    content_h: f32,
    left: f32,
    top: f32,
    scroll_x: bool,
    scroll_y: bool,
    clicks: u32,
    presses: u32,
}

impl Default for View {
    fn default() -> Self {
        View {
            scroll: ScrollHandle::new(),
            w: 200.0,
            h: 100.0,
            content_w: 800.0,
            content_h: 400.0,
            left: 0.0,
            top: 0.0,
            scroll_x: true,
            scroll_y: true,
            clicks: 0,
            presses: 0,
        }
    }
}

impl Render for View {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let v = div()
            .id("view")
            .w(self.w)
            .h(self.h)
            .track_scroll(&self.scroll)
            .on_click(cx.listener(|v: &mut View, _: &ClickEvent, _, _| v.clicks += 1))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v: &mut View, _: &MouseDownEvent, _, _| v.presses += 1),
            )
            .child(
                div()
                    .w(self.content_w)
                    .h(self.content_h)
                    .flex_shrink_0()
                    .bg(CONTENT),
            )
            .when(self.scroll_x, |v| v.overflow_x_scroll())
            .when(self.scroll_y, |v| v.overflow_y_scroll());
        div()
            .size_full()
            .bg(WHITE)
            .pl(self.left)
            .pt(self.top)
            .child(v)
    }
}

struct H {
    h: Harness,
    tw: TestWindow,
    view: Entity<View>,
}

impl H {
    fn new(set_up: impl FnOnce(&mut View)) -> H {
        let mut h = Harness::new();
        let mut v = View::default();
        set_up(&mut v);
        let view = h.app.new_entity(move |_| v);
        let tw = h.open(&view, 300.0, 200.0);
        H { h, tw, view }
    }
    fn offset(&self) -> Point {
        self.view.read(&self.h.app).scroll.offset()
    }
    fn set_offset(&mut self, p: Point) {
        self.view.update(&mut self.h.app, |v, cx| {
            v.scroll.set_offset(p);
            cx.notify();
        });
        self.tw.settle(&mut self.h.app);
    }
    fn quads(&self, c: atrament_base::Color) -> Vec<Quad> {
        self.h
            .window(&self.tw)
            .scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) if q.background.color == c => Some(*q),
                _ => None,
            })
            .collect()
    }
    fn down(&mut self, p: Point) {
        self.tw
            .simulate_mouse_down(&mut self.h.app, p, MouseButton::Left, Modifiers::NONE, 1);
    }
    fn move_to(&mut self, p: Point) {
        self.tw
            .simulate_mouse_move(&mut self.h.app, p, Some(MouseButton::Left));
    }
    fn up(&mut self, p: Point) {
        self.tw
            .simulate_mouse_up(&mut self.h.app, p, MouseButton::Left, Modifiers::NONE, 1);
    }
    fn drag(&mut self, from: Point, steps: &[Point], button: MouseButton) {
        self.tw
            .simulate_mouse_down(&mut self.h.app, from, button, Modifiers::NONE, 1);
        let mut at = from;
        for &d in steps {
            at += d;
            self.tw
                .simulate_mouse_move(&mut self.h.app, at, Some(button));
        }
        self.tw
            .simulate_mouse_up(&mut self.h.app, at, button, Modifiers::NONE, 1);
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

fn same(a: Rect, b: Rect) -> bool {
    near(a.left(), b.left())
        && near(a.top(), b.top())
        && near(a.width(), b.width())
        && near(a.height(), b.height())
}

#[test]
fn drag_the_sideways_thumb() {
    let mut h = H::new(|_| {});
    assert_eq!(h.offset(), Point::default());
    let on = pt(22.0, 95.0);
    h.down(on);
    assert_eq!(h.view.read(&h.h.app).presses, 0);
    h.move_to(pt(on.x + 49.0, on.y));
    assert!((h.offset().x - 200.0).abs() < 1.0, "{}", h.offset().x);
    assert_eq!(h.offset().y, 0.0);
    h.move_to(pt(on.x + 1000.0, on.y));
    assert_eq!(h.offset().x, 600.0);
    h.up(pt(on.x + 1000.0, on.y));
    assert_eq!(h.view.read(&h.h.app).clicks, 0);
    h.tw.simulate_mouse_move(&mut h.h.app, on, None);
    assert_eq!(h.offset().x, 600.0);
}

#[test]
fn drag_the_vertical_thumb() {
    let mut h = H::new(|_| {});
    let on = pt(195.0, 12.0);
    h.down(on);
    assert_eq!(h.view.read(&h.h.app).presses, 0);
    h.move_to(pt(on.x, on.y + 24.0));
    assert!((h.offset().y - 100.0).abs() < 1.0);
    h.move_to(pt(on.x, on.y + 48.0));
    assert!((h.offset().y - 200.0).abs() < 1.0);
    h.up(pt(on.x, on.y + 48.0));
    assert_eq!(h.view.read(&h.h.app).clicks, 0);
}

#[test]
fn press_beside_the_thumb_is_the_contents() {
    let mut h = H::new(|_| {});
    h.tw.simulate_click(&mut h.h.app, pt(100.0, 40.0));
    assert_eq!(h.view.read(&h.h.app).clicks, 1);
    h.down(pt(100.0, 40.0));
    h.move_to(pt(150.0, 40.0));
    h.up(pt(150.0, 40.0));
    assert_eq!(h.offset(), Point::default());
}

#[test]
fn thumbs_are_painted_where_the_offset_puts_them() {
    let mut h = H::new(|v| {
        v.left = 30.0;
        v.top = 20.0;
    });
    h.set_offset(pt(400.0, 150.0));
    let thumbs = h.quads(THUMB);
    assert_eq!(thumbs.len(), 2);
    assert!(
        same(
            thumbs[0].bounds,
            Rect::from_xywh(30.0 + 2.0 + 98.0, 20.0 + 100.0 - 8.0, 49.0, 6.0)
        ),
        "{:?}",
        thumbs[0].bounds
    );
    assert!(
        same(
            thumbs[1].bounds,
            Rect::from_xywh(30.0 + 200.0 - 8.0, 20.0 + 2.0 + 36.0, 6.0, 24.0)
        ),
        "{:?}",
        thumbs[1].bounds
    );
    for q in &thumbs {
        assert_eq!(q.corner_radii.top_left, 3.0);
        assert_eq!(q.corner_radii.bottom_right, 3.0);
    }
    let from = pt(30.0 + 200.0 - 5.0, 20.0 + 2.0 + 36.0 + 10.0);
    h.down(from);
    h.move_to(pt(from.x, from.y + 12.0));
    assert!(near(h.offset().y, 200.0), "{}", h.offset().y);
    let thumbs = h.quads(THUMB);
    assert!(same(
        thumbs[1].bounds,
        Rect::from_xywh(30.0 + 200.0 - 8.0, 20.0 + 2.0 + 48.0, 6.0, 24.0)
    ));
    h.up(pt(from.x, from.y + 12.0));
}

#[test]
fn drag_from_an_offset_both_ways() {
    let mut h = H::new(|_| {});
    h.set_offset(pt(300.0, 150.0));
    h.drag(
        pt(2.0 + 73.5 + 5.0, 95.0),
        &[pt(49.0, 0.0)],
        MouseButton::Left,
    );
    assert!(near(h.offset().x, 500.0), "{}", h.offset().x);
    assert_eq!(h.offset().y, 150.0);
    h.drag(
        pt(195.0, 2.0 + 36.0 + 2.0),
        &[pt(0.0, 24.0)],
        MouseButton::Left,
    );
    assert!(near(h.offset().y, 250.0), "{}", h.offset().y);
    assert!(near(h.offset().x, 500.0));
}

#[test]
fn only_the_left_mouse_button_drags() {
    let mut h = H::new(|_| {});
    h.drag(pt(22.0, 95.0), &[pt(49.0, 0.0)], MouseButton::Right);
    assert_eq!(h.offset(), Point::default());
}

#[test]
fn the_wheel_scrolls_during_a_drag() {
    let mut h = H::new(|_| {});
    h.down(pt(22.0, 95.0));
    h.tw.simulate_scroll(
        &mut h.h.app,
        pt(100.0, 40.0),
        pt(0.0, 30.0),
        Modifiers::NONE,
    );
    assert_eq!(h.offset(), pt(0.0, 30.0));
    h.move_to(pt(22.0 + 49.0, 95.0));
    assert!(near(h.offset().x, 200.0));
    h.up(pt(22.0 + 49.0, 95.0));
}

#[test]
fn a_view_scrolling_one_way_leaves_the_other_alone() {
    {
        let mut h = H::new(|v| {
            v.scroll_x = false;
            v.left = 30.0;
            v.top = 20.0;
        });
        h.set_offset(pt(0.0, 50.0));
        let thumbs = h.quads(THUMB);
        assert_eq!(thumbs.len(), 1);
        assert_eq!(thumbs[0].bounds.width(), 6.0);
        let content = h.quads(CONTENT);
        assert_eq!(content.len(), 1);
        assert_eq!(content[0].bounds.left(), 30.0);
        assert_eq!(content[0].bounds.top(), 20.0 - 50.0);
    }
    {
        let mut h = H::new(|v| {
            v.scroll_y = false;
            v.left = 30.0;
            v.top = 20.0;
        });
        h.set_offset(pt(100.0, 0.0));
        let thumbs = h.quads(THUMB);
        assert_eq!(thumbs.len(), 1);
        assert_eq!(thumbs[0].bounds.height(), 6.0);
        let content = h.quads(CONTENT);
        assert_eq!(content[0].bounds.left(), 30.0 - 100.0);
        assert_eq!(content[0].bounds.top(), 20.0);
    }
    for (content_w, count) in [(200.5, 1), (201.0, 2)] {
        let h = H::new(|v| v.content_w = content_w);
        let thumbs = h.quads(THUMB);
        assert_eq!(thumbs.len(), count);
        assert_eq!(thumbs.last().unwrap().bounds.width(), 6.0);
    }
}

#[test]
fn content_that_shrinks_pulls_the_offset_in() {
    let mut h = H::new(|_| {});
    h.set_offset(pt(600.0, 0.0));
    assert_eq!(h.offset().x, 600.0);
    h.view.update(&mut h.h.app, |v, cx| {
        v.content_w = 300.0;
        cx.notify();
    });
    h.tw.settle(&mut h.h.app);
    assert_eq!(h.offset().x, 100.0);
}

#[test]
fn a_short_track() {
    for (height, mv, offset) in [(24.0, 5.0, 0.0), (28.5, 0.25, 185.75)] {
        let mut h = H::new(|v| {
            v.scroll_x = false;
            v.h = height;
        });
        h.down(pt(195.0, 10.0));
        assert_eq!(h.view.read(&h.h.app).presses, 0);
        h.move_to(pt(195.0, 10.0 + mv));
        assert!(near(h.offset().y, offset), "{height}: {}", h.offset().y);
        h.up(pt(195.0, 10.0 + mv));
    }
}
