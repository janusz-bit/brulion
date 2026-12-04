//! tst_atrament_ui's cases in Rust: entities, effects, timers, the frame, clicks, hover, cursors,
//! focus and keys (bindings, contexts, sequences, capture), grown hit targets, drag and drop,
//! input handlers, scrolling, text, the scale factor, element state, appearance and safe area,
//! fonts added later, the platform's defaults, the cursor under a still pointer, pinches, which
//! wheels and presses the window takes.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use atrament_base::{Edges, Pixel, Point, Rect, pt, rgb};
use atrament_scene::Background;
use atrament_text::{FontCollection, FontSource};
use atrament_ui::platform::{
    Appearance, DragData, DragOffer, DropAction, Platform, PlatformWindow, ShareRequest, TaskId,
    drop_actions,
};
use atrament_ui::testplatform::{TestPlatform, ms};
use atrament_ui::*;
use common::{BLACK, BLUE, GREEN, Harness, RED, WHITE};

#[derive(Default)]
struct Counter {
    count: u32,
}

impl Render for Counter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(WHITE).child(
            div()
                .id("button")
                .absolute()
                .left(10.0)
                .top(10.0)
                .w(50.0)
                .h(30.0)
                .bg(RED)
                .hover(|s| s.background = Some(Background::solid(GREEN)))
                .cursor_pointer()
                .on_click(cx.listener(|this: &mut Counter, _: &ClickEvent, _, cx| {
                    this.count += 1;
                    cx.notify();
                })),
        )
    }
}

/// Small buttons (20 × 20) in a row, 10 px apart, from x = 40, y = 40, the third disabled, a
/// fourth under the first (y = 70); `overlay`: something that blocks the mouse over the gap
/// between the first and the fourth.
#[derive(Default)]
struct SmallButtons {
    clicks: [u32; 4],
    overlay: bool,
}

impl Render for SmallButtons {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div().size_full().bg(WHITE);
        for i in 0..4 {
            root = root.child(
                div()
                    .id(ElementId::number(i as u64))
                    .absolute()
                    .left(if i == 3 { 40.0 } else { 40.0 + 30.0 * i as f32 })
                    .top(if i == 3 { 70.0 } else { 40.0 })
                    .w(20.0)
                    .h(20.0)
                    .role(Role::Button)
                    .aria_label(["a", "b", "c", "d"][i])
                    .disabled(i == 2)
                    .on_click(
                        cx.listener(move |this: &mut SmallButtons, _: &ClickEvent, _, _| {
                            this.clicks[i] += 1
                        }),
                    ),
            );
        }
        if self.overlay {
            root = root.child(
                div()
                    .absolute()
                    .left(30.0)
                    .top(61.0)
                    .w(40.0)
                    .h(8.0)
                    .block_mouse(),
            );
        }
        root
    }
}

struct Row;

impl Render for Row {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex_row()
            .gap(10.0)
            .p(10.0)
            .bg(WHITE)
            .child(div().w(30.0).h_full().bg(RED))
            .child(div().flex_1().h_full().bg(GREEN))
            .child(div().w(30.0).h_full().bg(BLUE))
    }
}

#[derive(Default)]
struct Model {
    value: i32,
}

struct ModelEvent(i32);

struct Watcher {
    seen: u32,
    events: i32,
    _subscriptions: Vec<Subscription>,
}

impl Watcher {
    fn new(cx: &mut Context<Watcher>, model: &Entity<Model>) -> Watcher {
        Watcher {
            seen: 0,
            events: 0,
            _subscriptions: vec![
                cx.observe(model, |w: &mut Watcher, _| w.seen += 1),
                cx.subscribe(model, |w: &mut Watcher, e: &ModelEvent, _| w.events += e.0),
            ],
        }
    }
}

#[test]
fn entities_live_and_die() {
    let mut h = Harness::new();
    let released = Rc::new(RefCell::new(false));
    let weak;
    let _on_release;
    {
        let m = h.app.new_entity(|_| Model::default());
        m.update(&mut h.app, |model, _| model.value = 7);
        assert_eq!(m.read(&h.app).value, 7);
        weak = m.downgrade();
        assert!(weak.upgrade().is_some());
        let r = released.clone();
        _on_release = h.app.on_release(m.id(), move |_| *r.borrow_mut() = true);
        let _copy = m.clone();
        assert_eq!(h.app.entity_count(), 1);
    }
    // The last handle is gone: released when the next update ends.
    h.app.update(|_| {});
    assert!(*released.borrow());
    assert!(weak.upgrade().is_none());
    assert_eq!(h.app.entity_count(), 0);
    assert!(weak.update(&mut h.app, |_, _| ()).is_none());
    // A new entity reuses the slot under another generation: the old weak handle stays dead.
    let other = h.app.new_entity(|_| Model::default());
    assert!(weak.upgrade().is_none());
    assert!(other.downgrade().upgrade().is_some());
}

#[test]
fn observe_and_subscribe() {
    let mut h = Harness::new();
    let model = h.app.new_entity(|_| Model::default());
    let watcher = h.app.new_entity(|cx| Watcher::new(cx, &model));
    model.update(&mut h.app, |m, cx| {
        m.value = 1;
        cx.notify();
        cx.notify(); // coalesced: one notification per update
        cx.emit(ModelEvent(5));
    });
    assert_eq!(watcher.read(&h.app).seen, 1);
    assert_eq!(watcher.read(&h.app).events, 5);
    // Notifications are effects: they run when the outermost update ends.
    let (m, w) = (model.clone(), watcher.clone());
    h.app.update(move |app| {
        m.update(app, |_, cx| cx.notify());
        assert_eq!(w.read(app).seen, 1);
    });
    assert_eq!(watcher.read(&h.app).seen, 2);
    // A watcher gone: its subscriptions go with it.
    drop(watcher);
    model.update(&mut h.app, |_, cx| cx.notify());
    assert_eq!(h.app.entity_count(), 1);
}

#[test]
fn timers_on_the_virtual_clock() {
    let mut h = Harness::new();
    let fired = Rc::new(RefCell::new(0));
    let f = fired.clone();
    let _a = h.app.set_timeout(ms(100), move |_| *f.borrow_mut() += 1);
    let f = fired.clone();
    let b = h.app.set_timeout(ms(50), move |_| *f.borrow_mut() += 10);
    h.platform.advance_clock(&mut h.app, ms(60));
    assert_eq!(*fired.borrow(), 10);
    drop(b);
    {
        let f = fired.clone();
        let _c = h.app.set_timeout(ms(10), move |_| *f.borrow_mut() += 100);
    } // dropped
    h.app.update(|_| {}); // (the cancelled timers go at the end of an update)
    h.platform.advance_clock(&mut h.app, ms(60));
    assert_eq!(*fired.borrow(), 11);
    assert_eq!(h.platform.pending_timers(), 0);
}

#[test]
fn paints_the_tree() {
    let mut h = Harness::new();
    let v = h.app.new_entity(|_| Counter::default());
    let tw = h.open(&v, 200.0, 100.0);
    assert!(tw.frames_presented() >= 1);
    assert_near!(tw, 30, 25, RED);
    assert_near!(tw, 150, 80, WHITE);
    assert_near!(tw, 9, 25, WHITE);
}

#[test]
fn flex_row_layout() {
    let mut h = Harness::new();
    let v = h.app.new_entity(|_| Row);
    let tw = h.open(&v, 200.0, 50.0);
    // p(10): red 10–40, gap 10, green 50–150, gap, blue 160–190.
    for (x, c) in [
        (5, WHITE),
        (12, RED),
        (39, RED),
        (45, WHITE),
        (52, GREEN),
        (148, GREEN),
        (155, WHITE),
        (165, BLUE),
        (195, WHITE),
    ] {
        assert_near!(tw, x, 25, c);
    }
    assert_near!(tw, 100, 5, WHITE);
}

#[test]
fn click_and_hover() {
    let mut h = Harness::new();
    let counter = h.app.new_entity(|_| Counter::default());
    let tw = h.open(&counter, 200.0, 100.0);
    assert_near!(tw, 30, 25, RED);
    tw.simulate_mouse_move(&mut h.app, pt(30.0, 25.0), None);
    assert_near!(tw, 30, 25, GREEN);
    tw.simulate_click(&mut h.app, pt(30.0, 25.0));
    assert_eq!(counter.read(&h.app).count, 1);
    tw.simulate_click(&mut h.app, pt(30.0, 25.0));
    assert_eq!(counter.read(&h.app).count, 2);
    tw.simulate_click(&mut h.app, pt(150.0, 80.0)); // outside
    assert_eq!(counter.read(&h.app).count, 2);
    assert_near!(tw, 30, 25, RED);
    tw.simulate_mouse_move(&mut h.app, pt(30.0, 25.0), None);
    tw.simulate_mouse_exit(&mut h.app);
    assert_near!(tw, 30, 25, RED);
}

#[test]
fn release_outside_is_no_click() {
    let mut h = Harness::new();
    let counter = h.app.new_entity(|_| Counter::default());
    let tw = h.open(&counter, 200.0, 100.0);
    let none = Modifiers::NONE;
    tw.simulate_mouse_move(&mut h.app, pt(30.0, 25.0), None);
    tw.simulate_mouse_down(&mut h.app, pt(30.0, 25.0), MouseButton::Left, none, 1);
    tw.simulate_mouse_move(&mut h.app, pt(150.0, 80.0), Some(MouseButton::Left));
    tw.simulate_mouse_up(&mut h.app, pt(150.0, 80.0), MouseButton::Left, none, 1);
    assert_eq!(counter.read(&h.app).count, 0);
    tw.simulate_mouse_down(&mut h.app, pt(150.0, 80.0), MouseButton::Left, none, 1);
    tw.simulate_mouse_move(&mut h.app, pt(30.0, 25.0), Some(MouseButton::Left));
    tw.simulate_mouse_up(&mut h.app, pt(30.0, 25.0), MouseButton::Left, none, 1);
    assert_eq!(counter.read(&h.app).count, 0);
}

#[test]
fn cursor_follows_hover() {
    let mut h = Harness::new();
    let v = h.app.new_entity(|_| Counter::default());
    let tw = h.open(&v, 200.0, 100.0);
    tw.simulate_mouse_move(&mut h.app, pt(30.0, 25.0), None);
    assert_eq!(tw.cursor(), CursorStyle::PointingHand);
    tw.simulate_mouse_move(&mut h.app, pt(150.0, 80.0), None);
    assert_eq!(tw.cursor(), CursorStyle::Arrow);
}

struct Keys {
    focus: FocusHandle,
    log: Vec<String>,
}

impl Render for Keys {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .key_context("Workspace")
            .on_action(
                "workspace::save",
                cx.action_listener(|k: &mut Keys, _, _| k.log.push("save".into())),
            )
            .child(
                div()
                    .id("editor")
                    .w(100.0)
                    .h(50.0)
                    .track_focus(&self.focus)
                    .key_context("Editor")
                    .on_key_down(cx.listener(|k: &mut Keys, e: &KeyDownEvent, _, _| {
                        k.log.push(format!("key:{}", e.keystroke))
                    }))
                    .on_action(
                        "editor::bold",
                        cx.action_listener(|k: &mut Keys, _, _| k.log.push("bold".into())),
                    ),
            )
    }
}

fn keys(h: &mut Harness) -> Entity<Keys> {
    h.app.new_entity(|cx| Keys {
        focus: cx.focus_handle(),
        log: Vec::new(),
    })
}

#[test]
fn keys_focus_and_bindings() {
    let mut h = Harness::new();
    h.app.keymap_mut().bind("ctrl-b", "editor::bold", "Editor");
    h.app
        .keymap_mut()
        .bind("ctrl-s", "workspace::save", "Workspace");
    let keys = keys(&mut h);
    let tw = h.open(&keys, 200.0, 100.0);
    // Nothing focused: keys reach no element and no context's bindings (as in GPUI).
    tw.simulate_keystrokes(&mut h.app, "x ctrl-s");
    assert!(keys.read(&h.app).log.is_empty());
    tw.simulate_click(&mut h.app, pt(20.0, 20.0));
    assert!(keys.read(&h.app).focus.is_focused(h.window(&tw)));
    tw.simulate_keystrokes(&mut h.app, "x ctrl-b ctrl-s");
    assert_eq!(
        keys.read(&h.app).log,
        ["key:x", "key:ctrl-b", "bold", "key:ctrl-s", "save"]
    );
    assert!(h.with_window(&tw, |w, cx| w.dispatch_action("editor::bold", cx)));
    assert!(!h.with_window(&tw, |w, cx| w.dispatch_action("nothing::here", cx)));
    h.with_window(&tw, |w, _| w.blur());
    assert!(!keys.read(&h.app).focus.is_focused(h.window(&tw)));
}

#[test]
fn key_sequences() {
    let mut h = Harness::new();
    h.app
        .keymap_mut()
        .bind("ctrl-k ctrl-s", "workspace::save", "");
    let keys = keys(&mut h);
    let tw = h.open(&keys, 200.0, 100.0);
    tw.simulate_click(&mut h.app, pt(20.0, 20.0));
    let actions = |h: &Harness| -> Vec<String> {
        keys.read(&h.app)
            .log
            .iter()
            .filter(|e| !e.starts_with("key:"))
            .cloned()
            .collect()
    };
    tw.simulate_keystrokes(&mut h.app, "ctrl-k");
    assert!(actions(&h).is_empty());
    tw.simulate_keystrokes(&mut h.app, "ctrl-s");
    assert_eq!(actions(&h), ["save"]);
    tw.simulate_keystrokes(&mut h.app, "ctrl-k x ctrl-k ctrl-s");
    assert_eq!(actions(&h), ["save", "save"]);
}

/// A field shown only once asked: focused in the same update it appears.
struct LateField {
    focus: FocusHandle,
    shown: bool,
    log: Vec<String>,
}

impl Render for LateField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus;
        let listener = cx.listener(|f: &mut LateField, e: &KeyDownEvent, _, _| {
            f.log.push(format!("key:{}", e.keystroke))
        });
        div().size_full().when(self.shown, move |d| {
            d.child(
                div()
                    .w(100.0)
                    .h(30.0)
                    .track_focus(&focus)
                    .on_key_down(listener),
            )
        })
    }
}

#[test]
fn key_before_the_frame_reaches_the_new_focus() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|cx| LateField {
        focus: cx.focus_handle(),
        shown: false,
        log: Vec::new(),
    });
    let tw = h.open(&view, 200.0, 100.0);
    let focus = view.read(&h.app).focus;
    let v = view.clone();
    h.app.update_window(tw.id, move |w, cx| {
        v.update(cx, |f, cx| {
            f.shown = true;
            cx.notify();
        });
        w.focus(&focus);
    });
    // (No settle: the frame with the field is not drawn yet.)
    tw.simulate_keystrokes(&mut h.app, "x");
    assert_eq!(view.read(&h.app).log, ["key:x"]);
}

struct Capture {
    focus: FocusHandle,
    log: Vec<String>,
}

impl Render for Capture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .capture_key_down(cx.listener(
                |c: &mut Capture, e: &KeyDownEvent, w: &mut Window, _| {
                    c.log.push(format!("capture:{}", e.keystroke));
                    if e.keystroke.key == "enter" {
                        w.stop_propagation();
                    }
                },
            ))
            .on_key_down(cx.listener(|c: &mut Capture, e: &KeyDownEvent, _, _| {
                c.log.push(format!("outer:{}", e.keystroke))
            }))
            .child(
                div()
                    .id("field")
                    .w(100.0)
                    .h(50.0)
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(|c: &mut Capture, e: &KeyDownEvent, _, _| {
                        c.log.push(format!("field:{}", e.keystroke))
                    })),
            )
    }
}

#[test]
fn capture_sees_keys_first() {
    let mut h = Harness::new();
    let capture = h.app.new_entity(|cx| Capture {
        focus: cx.focus_handle(),
        log: Vec::new(),
    });
    let tw = h.open(&capture, 200.0, 100.0);
    tw.simulate_click(&mut h.app, pt(20.0, 20.0));
    tw.simulate_keystrokes(&mut h.app, "x enter");
    assert_eq!(
        capture.read(&h.app).log,
        ["capture:x", "field:x", "outer:x", "capture:enter"]
    );
}

#[derive(Clone, Copy, PartialEq)]
enum SiblingListens {
    KeyDown,
    KeyUp,
    CaptureKeyDown,
    Action,
}

struct Siblings {
    listens: SiblingListens,
    focus: FocusHandle,
    heard: u32,
    focused_heard: u32,
}

impl Render for Siblings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let other = div().id("other").w(100.0).h(40.0);
        let other = match self.listens {
            SiblingListens::KeyDown => other
                .on_key_down(cx.listener(|s: &mut Siblings, _: &KeyDownEvent, _, _| s.heard += 1)),
            SiblingListens::KeyUp => {
                other.on_key_up(cx.listener(|s: &mut Siblings, _: &KeyUpEvent, _, _| s.heard += 1))
            }
            SiblingListens::CaptureKeyDown => other.capture_key_down(
                cx.listener(|s: &mut Siblings, _: &KeyDownEvent, _, _| s.heard += 1),
            ),
            SiblingListens::Action => other.on_action(
                "lista::nowa",
                cx.action_listener(|s: &mut Siblings, _, _| s.heard += 1),
            ),
        };
        div().size_full().flex_col().child(other).child(
            div()
                .id("field")
                .w(100.0)
                .h(40.0)
                .track_focus(&self.focus)
                .on_key_down(
                    cx.listener(|s: &mut Siblings, _: &KeyDownEvent, _, _| s.focused_heard += 1),
                ),
        )
    }
}

#[test]
fn siblings_keep_their_keys() {
    for listens in [
        SiblingListens::KeyDown,
        SiblingListens::KeyUp,
        SiblingListens::CaptureKeyDown,
        SiblingListens::Action,
    ] {
        let mut h = Harness::new();
        h.app.keymap_mut().bind("ctrl-n", "lista::nowa", "");
        let view = h.app.new_entity(|cx| Siblings {
            listens,
            focus: cx.focus_handle(),
            heard: 0,
            focused_heard: 0,
        });
        let tw = h.open(&view, 200.0, 100.0);
        let focus = view.read(&h.app).focus;
        h.with_window(&tw, |w, _| w.focus(&focus));
        tw.simulate_keystrokes(&mut h.app, "x ctrl-n");
        assert_eq!(view.read(&h.app).focused_heard, 2);
        assert_eq!(view.read(&h.app).heard, 0);
    }
}

struct ContextAround {
    inside: FocusHandle,
    outside: FocusHandle,
    added: u32,
}

impl Render for ContextAround {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex_col()
            .on_action(
                "lista::nowa",
                cx.action_listener(|c: &mut ContextAround, _, _| c.added += 1),
            )
            .child(
                div()
                    .key_context("Lista")
                    .child(div().id("in").w(100.0).h(30.0).track_focus(&self.inside)),
            )
            .child(div().id("out").w(100.0).h(30.0).track_focus(&self.outside))
    }
}

#[test]
fn context_around_the_focus() {
    let mut h = Harness::new();
    h.app.keymap_mut().bind("ctrl-n", "lista::nowa", "Lista");
    let view = h.app.new_entity(|cx| ContextAround {
        inside: cx.focus_handle(),
        outside: cx.focus_handle(),
        added: 0,
    });
    let tw = h.open(&view, 200.0, 100.0);
    let (inside, outside) = (view.read(&h.app).inside, view.read(&h.app).outside);
    h.with_window(&tw, |w, _| w.focus(&inside));
    tw.simulate_keystrokes(&mut h.app, "ctrl-n");
    assert_eq!(view.read(&h.app).added, 1);
    h.with_window(&tw, |w, _| w.focus(&outside));
    tw.simulate_keystrokes(&mut h.app, "ctrl-n");
    assert_eq!(view.read(&h.app).added, 1);
}

#[test]
fn tab_moves_the_focus_in_paint_order() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|cx| ContextAround {
        inside: cx.focus_handle(),
        outside: cx.focus_handle(),
        added: 0,
    });
    let tw = h.open(&view, 200.0, 100.0);
    let (inside, outside) = (view.read(&h.app).inside, view.read(&h.app).outside);
    h.with_window(&tw, |w, _| w.focus_next());
    assert!(inside.is_focused(h.window(&tw)));
    h.with_window(&tw, |w, _| w.focus_next());
    assert!(outside.is_focused(h.window(&tw)));
    h.with_window(&tw, |w, _| w.focus_next());
    assert!(inside.is_focused(h.window(&tw)));
    h.with_window(&tw, |w, _| w.focus_previous());
    assert!(outside.is_focused(h.window(&tw)));
}

#[test]
fn small_targets_grow_to_the_minimum() {
    let mut h = Harness::new();
    h.platform.set_minimum_hit_size(48.0);
    let view = h.app.new_entity(|_| SmallButtons::default());
    let tw = h.open(&view, 200.0, 100.0);
    tw.simulate_click(&mut h.app, pt(50.0, 28.0));
    assert_eq!(view.read(&h.app).clicks[0], 1);
    tw.simulate_click(&mut h.app, pt(34.0, 50.0));
    assert_eq!(view.read(&h.app).clicks[0], 2);
    tw.simulate_click(&mut h.app, pt(50.0, 12.0));
    assert_eq!(view.read(&h.app).clicks[0], 2);
    tw.simulate_click(&mut h.app, pt(50.0, 62.0));
    assert_eq!(view.read(&h.app).clicks[0], 3);
    tw.simulate_click(&mut h.app, pt(50.0, 68.0));
    assert_eq!(view.read(&h.app).clicks[3], 1);
    assert_eq!(view.read(&h.app).clicks[1], 0);
}

#[test]
fn nearest_grown_target_takes_the_tap() {
    let mut h = Harness::new();
    h.platform.set_minimum_hit_size(48.0);
    let view = h.app.new_entity(|_| SmallButtons::default());
    let tw = h.open(&view, 200.0, 100.0);
    tw.simulate_click(&mut h.app, pt(62.0, 50.0));
    tw.simulate_click(&mut h.app, pt(68.0, 50.0));
    assert_eq!(view.read(&h.app).clicks[0], 1);
    assert_eq!(view.read(&h.app).clicks[1], 1);
    tw.simulate_click(&mut h.app, pt(98.0, 50.0));
    assert_eq!(view.read(&h.app).clicks[1], 2);
    assert_eq!(view.read(&h.app).clicks[2], 0);
    tw.simulate_click(&mut h.app, pt(65.0, 50.0));
    assert_eq!(view.read(&h.app).clicks[1], 3);
}

#[test]
fn growing_stops_at_what_blocks() {
    let mut h = Harness::new();
    h.platform.set_minimum_hit_size(48.0);
    let view = h.app.new_entity(|_| SmallButtons {
        overlay: true,
        ..Default::default()
    });
    let tw = h.open(&view, 200.0, 100.0);
    tw.simulate_click(&mut h.app, pt(50.0, 68.0));
    assert_eq!(view.read(&h.app).clicks[0], 0);
    assert_eq!(view.read(&h.app).clicks[3], 0);
    tw.simulate_click(&mut h.app, pt(50.0, 72.0));
    assert_eq!(view.read(&h.app).clicks[3], 1);
}

#[test]
fn growing_only_where_the_platform_asks() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|_| SmallButtons::default());
    let tw = h.open(&view, 200.0, 100.0);
    tw.simulate_click(&mut h.app, pt(50.0, 30.0));
    assert_eq!(view.read(&h.app).clicks[0], 0);
    tw.simulate_tap(&mut h.app, pt(150.0, 50.0));
    assert_eq!(view.read(&h.app).clicks, [0, 0, 0, 0]);
    tw.simulate_click(&mut h.app, pt(50.0, 50.0));
    assert_eq!(view.read(&h.app).clicks[0], 1);
}

#[test]
fn grown_targets_for_screen_readers() {
    let mut h = Harness::new();
    h.platform.set_minimum_hit_size(48.0);
    let view = h.app.new_entity(|_| SmallButtons::default());
    let tw = h.open(&view, 200.0, 100.0);
    h.with_window(&tw, |w, _| w.set_accessibility_enabled(true));
    let tree = h.window(&tw).accessibility_tree();
    let a = tree.find_by(Role::Button, "a").expect("button a");
    assert_eq!(a.bounds.width(), 48.0);
    assert_eq!(a.bounds.height(), 48.0);
    assert_eq!(a.bounds.center(), pt(50.0, 50.0));
}

#[derive(Default)]
struct DropTargets {
    files: Vec<String>,
    text: String,
    ended: Vec<DropAction>,
}

fn offers(o: &DragOffer, mime: &str) -> bool {
    o.mime_types.iter().any(|m| m == mime)
}

impl Render for DropTargets {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let me2 = cx.entity();
        let me3 = cx.entity();
        div()
            .size_full()
            .relative()
            .child(
                div()
                    .absolute()
                    .left(0.0)
                    .top(0.0)
                    .w(100.0)
                    .h(50.0)
                    .on_drag_over(|o, _, _, _| {
                        if offers(o, "text/uri-list") {
                            DropAction::Copy
                        } else {
                            DropAction::None
                        }
                    })
                    .on_drop(move |d, _, _, _, cx| {
                        let files = d.files.clone();
                        me.update(cx, |t, _| t.files = files);
                        !d.files.is_empty()
                    }),
            )
            .child(
                div()
                    .absolute()
                    .left(100.0)
                    .top(0.0)
                    .w(100.0)
                    .h(50.0)
                    .on_drag_over(|o, _, _, _| {
                        if offers(o, "text/plain") {
                            DropAction::Move
                        } else {
                            DropAction::None
                        }
                    })
                    .on_drop(move |d, a, _, _, cx| {
                        let mut plain = String::new();
                        for (mime, value) in &d.texts {
                            if mime == "text/plain" {
                                plain = format!(
                                    "{value}{}",
                                    if a == DropAction::Move { " (move)" } else { "" }
                                );
                            }
                        }
                        let p = plain.clone();
                        me2.update(cx, |t, _| t.text = p);
                        !plain.is_empty()
                    }),
            )
            .child(
                div()
                    .absolute()
                    .left(150.0)
                    .top(60.0)
                    .w(40.0)
                    .h(30.0)
                    .on_drag_over(|_, _, _, _| DropAction::Link),
            )
            .child(
                div()
                    .absolute()
                    .left(0.0)
                    .top(60.0)
                    .w(100.0)
                    .h(30.0)
                    .child(
                        div()
                            .absolute()
                            .left(80.0)
                            .top(0.0)
                            .w(20.0)
                            .h(30.0)
                            .on_mouse_down(MouseButton::Left, |_, w, _| w.stop_propagation()),
                    )
                    .draggable(
                        DragData {
                            texts: vec![("text/plain".into(), "zażółć".into())],
                            files: vec![],
                        },
                        drop_actions(&[DropAction::Copy, DropAction::Move]),
                        Some(Box::new(move |a, _, cx| {
                            me3.update(cx, |t, _| t.ended.push(a));
                        })),
                    ),
            )
    }
}

#[test]
fn drag_over_asks_the_element_under_it() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|_| DropTargets::default());
    let tw = h.open(&view, 200.0, 100.0);
    let files = DragOffer {
        mime_types: vec!["text/uri-list".into()],
        allowed: drop_actions(&[DropAction::Copy, DropAction::Move]),
    };
    let app = &mut h.app;
    assert_eq!(
        tw.simulate_drag_enter(app, pt(50.0, 25.0), files),
        DropAction::Copy
    );
    assert_eq!(
        tw.simulate_drag_move(app, pt(150.0, 25.0)),
        DropAction::None
    );
    assert_eq!(tw.simulate_drag_move(app, pt(50.0, 80.0)), DropAction::None);
    assert_eq!(tw.simulate_drag_move(app, pt(40.0, 20.0)), DropAction::Copy);
    tw.simulate_drag_leave(app);
    assert_eq!(tw.simulate_drag_move(app, pt(40.0, 20.0)), DropAction::None);
    let text = DragOffer {
        mime_types: vec!["text/plain".into()],
        allowed: drop_actions(&[DropAction::Move]),
    };
    assert_eq!(
        tw.simulate_drag_enter(app, pt(150.0, 25.0), text),
        DropAction::Move
    );
}

#[test]
fn drop_gives_the_data() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|_| DropTargets::default());
    let tw = h.open(&view, 200.0, 100.0);
    let app = &mut h.app;
    let offer = |m: &str, a| DragOffer {
        mime_types: vec![m.into()],
        allowed: drop_actions(&[a]),
    };
    let plain = |t: &str| DragData {
        texts: vec![("text/plain".into(), t.into())],
        files: vec![],
    };
    tw.simulate_drag_enter(
        app,
        pt(50.0, 25.0),
        offer("text/uri-list", DropAction::Copy),
    );
    let note = DragData {
        texts: vec![],
        files: vec!["/home/ja/Notatki/łąka.md".into()],
    };
    assert!(tw.simulate_drop(app, pt(50.0, 25.0), &note, DropAction::Copy));
    assert_eq!(view.read(app).files, ["/home/ja/Notatki/łąka.md"]);
    tw.simulate_drag_enter(app, pt(150.0, 25.0), offer("text/plain", DropAction::Move));
    assert!(tw.simulate_drop(app, pt(150.0, 25.0), &plain("gęś"), DropAction::Move));
    assert_eq!(view.read(app).text, "gęś (move)");
    tw.simulate_drag_enter(app, pt(50.0, 80.0), offer("text/plain", DropAction::Copy));
    assert!(!tw.simulate_drop(app, pt(50.0, 80.0), &plain("nic"), DropAction::Copy));
    assert_eq!(
        tw.simulate_drag_enter(app, pt(170.0, 75.0), offer("text/plain", DropAction::Link)),
        DropAction::Link
    );
    assert!(!tw.simulate_drop(app, pt(170.0, 75.0), &plain("nic"), DropAction::Link));
    assert_eq!(
        tw.simulate_drag_move(app, pt(170.0, 75.0)),
        DropAction::None
    );
}

#[test]
fn draggable_starts_past_the_slop() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|_| DropTargets::default());
    let tw = h.open(&view, 200.0, 100.0);
    let app = &mut h.app;
    let (l, n) = (MouseButton::Left, Modifiers::NONE);
    tw.simulate_mouse_move(app, pt(20.0, 75.0), None);
    tw.simulate_mouse_down(app, pt(20.0, 75.0), l, n, 1);
    tw.simulate_mouse_move(app, pt(21.0, 76.0), Some(l));
    tw.simulate_mouse_move(app, pt(28.0, 75.0), Some(l)); // the slop itself: not past it
    assert_eq!(tw.started_drags().len(), 0);
    tw.simulate_mouse_up(app, pt(28.0, 75.0), l, n, 1);
    tw.simulate_mouse_down(app, pt(150.0, 25.0), l, n, 1);
    tw.simulate_mouse_move(app, pt(150.0, 60.0), Some(l));
    tw.simulate_mouse_up(app, pt(150.0, 60.0), l, n, 1);
    assert_eq!(tw.started_drags().len(), 0);
    // A press on the note's button (it keeps its press) drags nothing.
    tw.simulate_mouse_down(app, pt(90.0, 75.0), l, n, 1);
    tw.simulate_mouse_move(app, pt(90.0, 95.0), Some(l));
    tw.simulate_mouse_up(app, pt(90.0, 95.0), l, n, 1);
    assert_eq!(tw.started_drags().len(), 0);
    tw.simulate_mouse_down(app, pt(20.0, 75.0), l, n, 1);
    tw.simulate_mouse_move(app, pt(40.0, 75.0), Some(l));
    tw.simulate_mouse_move(app, pt(60.0, 75.0), Some(l));
    assert_eq!(tw.started_drags().len(), 1);
    assert_eq!(tw.started_drags()[0].texts[0].1, "zażółć");
    tw.simulate_mouse_up(app, pt(60.0, 75.0), l, n, 1);
    tw.simulate_drag_ended(app, DropAction::Move);
    tw.simulate_drag_ended(app, DropAction::Copy);
    assert_eq!(view.read(app).ended, [DropAction::Move]);
    tw.simulate_mouse_down(app, pt(150.0, 25.0), l, n, 1);
    tw.simulate_mouse_move(app, pt(180.0, 25.0), Some(l));
    assert_eq!(tw.started_drags().len(), 1);
    tw.set_drag_and_drop(false);
    tw.simulate_mouse_up(app, pt(180.0, 25.0), l, n, 1);
    tw.simulate_mouse_down(app, pt(20.0, 75.0), l, n, 1);
    tw.simulate_mouse_move(app, pt(60.0, 75.0), Some(l));
    assert_eq!(tw.started_drags().len(), 2);
    tw.simulate_drag_ended(app, DropAction::Copy);
    assert_eq!(view.read(app).ended, [DropAction::Move]);
}

struct Plain;

impl Render for Plain {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div().size_full();
        for _ in 0..5 {
            root = root.child(div().w(10.0).h(10.0).bg(RED));
        }
        root.child(
            div()
                .w(10.0)
                .h(10.0)
                .on_click(cx.listener(|_: &mut Plain, _: &ClickEvent, _, _| {})),
        )
    }
}

#[test]
fn hitboxes_only_where_input_is_taken() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|_| Plain);
    let tw = h.open(&view, 200.0, 100.0);
    assert_eq!(h.window(&tw).last_frame_stats().hitboxes, 1);
}

struct Faded;

impl Render for Faded {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(WHITE)
            .flex_row()
            .child(
                div()
                    .w(40.0)
                    .h(40.0)
                    .opacity(0.5)
                    .child(div().w(40.0).h(40.0).bg(RED)),
            )
            .child(div().w(40.0).h(40.0).bg(BLUE))
    }
}

#[test]
fn opacity_fades_its_box_only() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|_| Faded);
    let tw = h.open(&view, 200.0, 100.0);
    let faded = tw.pixel(20, 20);
    assert!(
        faded.r > 240 && faded.g > 110 && faded.g < 145 && faded.b > 110 && faded.b < 145,
        "{faded:?}"
    );
    assert_near!(tw, 60, 20, BLUE);
}

/// A minimal text field: its own InputHandler over a string.
struct Field {
    focus: FocusHandle,
    text: String,
    selection: Selection,
    marked: Option<atrament_base::TextRange>,
}

struct FieldHandler(EntityId);

impl InputHandler for FieldHandler {
    fn text_for_range(&mut self, r: atrament_base::TextRange, cx: &mut App) -> String {
        cx.read_entity::<Field>(self.0).unwrap().text[r.start..r.end].to_string()
    }
    fn text_length(&mut self, cx: &mut App) -> usize {
        cx.read_entity::<Field>(self.0).unwrap().text.len()
    }
    fn selection(&mut self, cx: &mut App) -> Option<Selection> {
        Some(cx.read_entity::<Field>(self.0).unwrap().selection)
    }
    fn marked_range(&mut self, cx: &mut App) -> Option<atrament_base::TextRange> {
        cx.read_entity::<Field>(self.0).unwrap().marked
    }
    fn replace_text(
        &mut self,
        r: Option<atrament_base::TextRange>,
        t: &str,
        _: &mut Window,
        cx: &mut App,
    ) {
        cx.update_entity::<Field, _>(self.0, |f, cx| {
            let range = r.or(f.marked).unwrap_or(f.selection.range());
            f.text.replace_range(range.start..range.end, t);
            f.selection = Selection::caret(range.start + t.len());
            f.marked = None;
            cx.notify();
        });
    }
    fn replace_and_mark_text(
        &mut self,
        r: Option<atrament_base::TextRange>,
        t: &str,
        _: Option<atrament_base::TextRange>,
        _: &mut Window,
        cx: &mut App,
    ) {
        cx.update_entity::<Field, _>(self.0, |f, cx| {
            let range = r.or(f.marked).unwrap_or(f.selection.range());
            f.text.replace_range(range.start..range.end, t);
            f.marked = Some(atrament_base::TextRange::new(
                range.start,
                range.start + t.len(),
            ));
            f.selection = Selection::caret(range.start + t.len());
            cx.notify();
        });
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut App) {
        cx.update_entity::<Field, _>(self.0, |f, _| f.marked = None);
    }
    fn set_selection(&mut self, s: Selection, _: &mut Window, cx: &mut App) {
        cx.update_entity::<Field, _>(self.0, |f, _| f.selection = s);
    }
    fn bounds_for_range(&mut self, _: atrament_base::TextRange, _: &mut App) -> Option<Rect> {
        Some(Rect::from_xywh(0.0, 0.0, 10.0, 10.0))
    }
    fn offset_for_point(&mut self, _: Point, _: &mut App) -> Option<usize> {
        Some(0)
    }
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus;
        let id = cx.entity_id();
        div().size_full().track_focus(&focus).child(
            canvas(move |_, w, _| w.handle_input(&focus, Rc::new(RefCell::new(FieldHandler(id)))))
                .w(100.0)
                .h(20.0),
        )
    }
}

#[test]
fn input_handler_typing() {
    let mut h = Harness::new();
    let field = h.app.new_entity(|cx| Field {
        focus: cx.focus_handle(),
        text: String::new(),
        selection: Selection::default(),
        marked: None,
    });
    let tw = h.open(&field, 200.0, 100.0);
    assert!(h.window(&tw).input_handler().is_none());
    tw.simulate_click(&mut h.app, pt(10.0, 10.0));
    assert!(field.read(&h.app).focus.is_focused(h.window(&tw)));
    assert!(h.window(&tw).input_handler().is_some());
    tw.simulate_typing(&mut h.app, "żółw");
    assert_eq!(field.read(&h.app).text, "żółw");
    // Composition: marked text replaced as the input method changes its mind, then committed.
    tw.simulate_composition(&mut h.app, "ą", None);
    assert_eq!(field.read(&h.app).text, "żółwą");
    assert!(field.read(&h.app).marked.is_some());
    tw.simulate_composition(&mut h.app, "ąb", None);
    assert_eq!(field.read(&h.app).text, "żółwąb");
    tw.simulate_commit(&mut h.app, "ę");
    assert_eq!(field.read(&h.app).text, "żółwę");
    assert!(field.read(&h.app).marked.is_none());
    tw.simulate_keystrokes(&mut h.app, "ctrl-a");
    assert_eq!(field.read(&h.app).text, "żółwę");
    assert!(tw.input_state_changes() > 0);
}

struct Scroller;

impl Render for Scroller {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("scroller")
            .size_full()
            .flex_col()
            .overflow_y_scroll()
            .hide_scrollbar()
            .children((0..20).map(|i| {
                div()
                    .h(50.0)
                    .flex_shrink_0()
                    .bg(if i % 2 == 1 { RED } else { BLUE })
            }))
    }
}

#[test]
fn wheel_scrolls() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|_| Scroller);
    let tw = h.open(&view, 100.0, 100.0);
    let app = &mut h.app;
    assert_near!(tw, 50, 10, BLUE);
    assert_near!(tw, 50, 60, RED);
    assert!(tw.simulate_scroll(app, pt(50.0, 50.0), pt(0.0, 50.0), Modifiers::NONE));
    assert_near!(tw, 50, 10, RED);
    tw.simulate_scroll(app, pt(50.0, 50.0), pt(0.0, 100000.0), Modifiers::NONE);
    assert_near!(tw, 50, 10, BLUE);
    assert_near!(tw, 50, 60, RED);
    // At the end, a wheel further is not the window's: the page around would scroll.
    assert!(!tw.simulate_scroll(app, pt(50.0, 50.0), pt(0.0, 10.0), Modifiers::NONE));
    tw.simulate_scroll(app, pt(50.0, 50.0), pt(0.0, -100000.0), Modifiers::NONE);
    assert_near!(tw, 50, 10, BLUE);
}

struct Labels {
    label: String,
    width: f32,
}

impl Render for Labels {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(WHITE).p(4.0).child(
            div()
                .w(self.width)
                .text_size(16.0)
                .text_color(BLACK)
                .font_family("Brulion Inter")
                .child(self.label.clone()),
        )
    }
}

#[test]
fn text_wraps_in_a_narrow_column() {
    let mut h = Harness::new();
    let labels = h.app.new_entity(|_| Labels {
        label: "Zażółć gęślą jaźń".into(),
        width: 300.0,
    });
    let tw = h.open(&labels, 400.0, 200.0);
    let ink_rows = |tw: &atrament_ui::testplatform::TestWindow| {
        (0..200)
            .filter(|&y| (0..400).any(|x| tw.pixel(x, y).r < 128))
            .count()
    };
    let wide = ink_rows(&tw);
    assert!(wide > 8 && wide < 30, "{wide}");
    labels.update(&mut h.app, |l, cx| {
        l.width = 60.0;
        cx.notify();
    });
    tw.settle(&mut h.app);
    let narrow = ink_rows(&tw);
    assert!(narrow > wide * 2, "{narrow}");
    assert!(h.window(&tw).last_frame_stats().primitives > 10);
}

#[test]
fn scale_factor_doubles_pixels() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|_| Row);
    let tw = h.open_scaled(&view, 200.0, 50.0, 2.0);
    assert_eq!(tw.image().width, 400);
    assert_near!(tw, 25, 50, RED);
    assert_near!(tw, 85, 50, WHITE);
    assert_near!(tw, 105, 50, GREEN);
    tw.set_scale_factor(&mut h.app, 1.0);
    assert_eq!(tw.image().width, 200);
    assert_near!(tw, 25, 25, RED);
    assert_near!(tw, 52, 25, GREEN);
}

struct Stateful {
    show: bool,
}

impl Render for Stateful {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if !self.show {
            return div().size_full();
        }
        div().size_full().child(
            div()
                .id("inner")
                .w(50.0)
                .h(50.0)
                .bg(RED)
                .hover(|s| s.background = Some(Background::solid(GREEN))),
        )
    }
}

#[test]
fn element_state_follows_the_element() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|_| Stateful { show: true });
    let tw = h.open(&view, 200.0, 100.0);
    tw.simulate_mouse_move(&mut h.app, pt(20.0, 20.0), None);
    assert_near!(tw, 20, 20, GREEN);
    view.update(&mut h.app, |s, cx| {
        s.show = false;
        cx.notify();
    });
    tw.settle(&mut h.app);
    tw.simulate_mouse_move(&mut h.app, pt(150.0, 80.0), None);
    view.update(&mut h.app, |s, cx| {
        s.show = true;
        cx.notify();
    });
    tw.settle(&mut h.app);
    assert_near!(tw, 20, 20, RED);
}

#[derive(Default)]
struct Looks {
    seen: Appearance,
    insets: Edges,
}

impl Render for Looks {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.seen = w.appearance();
        self.insets = w.safe_area();
        div()
            .size_full()
            .flex_col()
            .bg(if self.seen.dark { BLACK } else { WHITE })
            .pt(self.insets.top)
            .child(div().w_full().h(10.0).bg(RED))
            .child(div().flex_1())
            .child(
                div()
                    .w_full()
                    .h(self.insets.bottom)
                    .flex_shrink_0()
                    .bg(BLUE),
            )
    }
}

#[test]
fn appearance_draws_a_frame() {
    let mut h = Harness::new();
    let looks = h.app.new_entity(|_| Looks::default());
    let tw = h.open(&looks, 100.0, 100.0);
    assert_eq!(h.window(&tw).appearance(), Appearance::default());
    assert_near!(tw, 50, 50, WHITE);
    let frames = tw.frames_presented();
    let night = Appearance {
        dark: true,
        reduced_motion: true,
        high_contrast: true,
        text_scale: 1.3,
    };
    tw.set_appearance(&mut h.app, night);
    assert_eq!(tw.frames_presented(), frames + 1);
    assert_eq!(looks.read(&h.app).seen, night);
    assert_near!(tw, 50, 50, BLACK);
    tw.set_appearance(&mut h.app, Appearance::default());
    assert_near!(tw, 50, 50, WHITE);
}

#[test]
fn safe_area_reaches_views() {
    let mut h = Harness::new();
    let looks = h.app.new_entity(|_| Looks::default());
    let tw = h.open(&looks, 100.0, 200.0);
    assert_near!(tw, 50, 5, RED);
    let frames = tw.frames_presented();
    let bars = Edges::new(24.0, 0.0, 16.0, 0.0);
    tw.set_safe_area(&mut h.app, bars);
    assert_eq!(tw.frames_presented(), frames + 1);
    assert_eq!(looks.read(&h.app).insets, bars);
    assert_near!(tw, 50, 5, WHITE);
    assert_near!(tw, 50, 30, RED);
    assert_near!(tw, 50, 190, BLUE);
    assert_near!(tw, 50, 180, WHITE);
}

#[test]
fn share_goes_to_the_platform() {
    let h = Harness::new();
    assert!(h.platform.last_share().is_none());
    let note = ShareRequest {
        title: "Udostępnij notatkę".into(),
        text: "Zażółć gęślą jaźń".into(),
        files: vec!["/notatki/dziennik/2026-11-30.md".into()],
        mime_type: "text/markdown".into(),
    };
    assert!(h.app.share(&note));
    assert_eq!(h.platform.last_share(), Some(note));
    h.platform.set_share_sheet(false);
    let link = ShareRequest {
        text: "https://example.org/ą".into(),
        ..Default::default()
    };
    assert!(!h.app.share(&link));
    assert_eq!(
        h.platform.last_share().unwrap().text,
        "https://example.org/ą"
    );
}

#[test]
fn damage_of_a_frame() {
    let mut h = Harness::new();
    let counter = h.app.new_entity(|_| Counter::default());
    let tw = h.open(&counter, 200.0, 100.0);
    // The first frame: everything; a hover: only the button.
    assert_eq!(h.window(&tw).scene().damage(), None);
    tw.simulate_mouse_move(&mut h.app, pt(30.0, 25.0), None);
    let damage = h.window(&tw).scene().damage().expect("a damaged rectangle");
    assert_eq!(damage, Rect::from_xywh(10.0, 10.0, 50.0, 30.0));
}

#[test]
fn closing_a_window_releases_its_root() {
    let mut h = Harness::new();
    let counter = h.app.new_entity(|_| Counter::default());
    let tw = h.open(&counter, 200.0, 100.0);
    let weak = counter.downgrade();
    drop(counter);
    h.app.update(|_| {});
    assert!(
        weak.upgrade().is_some(),
        "the window keeps its root view alive"
    );
    h.app.close_window(tw.id);
    assert!(weak.upgrade().is_none());
    assert_eq!(h.app.entity_count(), 0);
}

#[test]
fn a_timer_of_an_entity() {
    struct Blink {
        on: bool,
        _timer: Option<Subscription>,
    }
    let platform = TestPlatform::new();
    let mut app = App::new(platform.clone(), common::fonts());
    let blink = app.new_entity(|cx| Blink {
        on: false,
        _timer: Some(cx.set_timeout(Duration::from_millis(500), |b: &mut Blink, _| b.on = true)),
    });
    platform.advance_clock(&mut app, ms(499));
    assert!(!blink.read(&app).on);
    platform.advance_clock(&mut app, ms(1));
    assert!(blink.read(&app).on);
}

#[test]
fn colour_glyphs_drawn_in_colour() {
    // atrament-text's COLR test font: "A" a red square, "C" blue with a red middle — whatever
    // the text's colour (black here).
    struct Emoji;
    impl Render for Emoji {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .bg(WHITE)
                .p(10.0)
                .font_family("Atrament Color Test")
                .text_size(50.0)
                .text_color(BLACK)
                .child("AC")
        }
    }
    let mut h = Harness::new();
    let font = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../atrament-text/tests/data/atrament-color-test.ttf");
    assert_eq!(h.app.add_font_file(font), 1);
    let view = h.app.new_entity(|_| Emoji);
    let tw = h.open(&view, 200.0, 100.0);
    let sprites = h
        .window(&tw)
        .scene()
        .primitives()
        .iter()
        .filter(|p| matches!(p, atrament_scene::Primitive::ColorSprite(_)))
        .count();
    assert_eq!(sprites, 2);
    // The squares (40 px, the em 50 px) on the baseline: "A" from x 10, "C" from x 60.
    let baseline = (0..100)
        .rev()
        .find(|&y| tw.pixel(30, y).r > 200 && tw.pixel(30, y).g < 50);
    let y = baseline.expect("the red square") - 20;
    assert!(common::near(tw.pixel(30, y), RED), "{:?}", tw.pixel(30, y));
    assert!(common::near(tw.pixel(62, y), BLUE), "{:?}", tw.pixel(62, y));
    assert!(common::near(tw.pixel(80, y), RED), "{:?}", tw.pixel(80, y));
}

/// "Cześć 😀" in Brulion Inter, its layout tracked.
struct Greeting {
    handle: TextLayoutHandle,
}

impl Render for Greeting {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(WHITE)
            .text_color(BLACK)
            .font_family("Brulion Inter")
            .child(text("Cześć 😀").track_layout(&self.handle))
    }
}

#[test]
fn fonts_added_draw_the_next_frame() {
    let dir = common::font_dir();
    let mut fonts = FontCollection::new();
    assert_eq!(
        fonts
            .add_font_file(dir.join("ui/BrulionInter-Regular.ttf"))
            .len(),
        1
    );
    fonts.set_fallback_families(&["Brulion Emoji"]);
    let platform = TestPlatform::new();
    let mut app = App::new(platform.clone(), fonts);
    let size = atrament_base::Size {
        width: 200.0,
        height: 40.0,
    };
    let handle = TextLayoutHandle::new();
    let greeting = app.new_entity({
        let handle = handle.clone();
        move |_| Greeting { handle }
    });
    let tw = platform.open_window(&mut app, size, 1.0, greeting.view());
    let second = app.new_entity(|_| Greeting {
        handle: TextLayoutHandle::new(),
    });
    let other = platform.open_window(&mut app, size, 1.0, second.view());
    tw.settle(&mut app);
    other.settle(&mut app);
    let last_glyph = || *handle.layout().expect("laid out").glyphs().last().unwrap();
    assert_eq!(last_glyph().glyph, 0); // Inter's .notdef
    let generation = |app: &App| app.text_system().borrow().fonts().generation();
    let before = generation(&app);

    let emoji = Arc::new(std::fs::read(dir.join("BrulionEmoji.ttf")).expect("the emoji font"));
    app.add_fonts(&[FontSource::Bytes(emoji.clone())]);
    assert_eq!(generation(&app), before + 1);
    assert!(tw.frame_requested());
    assert!(other.frame_requested());
    assert_eq!(tw.settle(&mut app), 1);
    assert_eq!(other.settle(&mut app), 1);
    let glyph = last_glyph();
    let family = app
        .text_system()
        .borrow()
        .fonts()
        .face_info(glyph.face)
        .family
        .clone();
    assert_eq!(family, "Brulion Emoji");
    assert_ne!(glyph.glyph, 0);

    // A font it has (as bytes or as a file), bytes that are no font, nothing: no frame.
    app.add_fonts(&[
        FontSource::Bytes(emoji),
        FontSource::File(dir.join("BrulionEmoji.ttf")),
    ]);
    app.add_fonts(&[FontSource::Bytes(Arc::new(vec![0; 64]))]);
    app.add_fonts(&[]);
    assert_eq!(generation(&app), before + 1);
    assert!(!tw.frame_requested());
    assert!(!other.frame_requested());
}

#[test]
fn platform_defaults_change_nothing() {
    // A platform and a window that override none of the additions: no share sheet, Android's
    // fling limits, the default appearance, no safe area.
    struct Bare;
    impl Platform for Bare {
        fn post(&self, _: TaskId) {}
        fn post_delayed(&self, _: Duration, _: TaskId) {}
        fn cancel(&self, _: TaskId) {}
        fn now(&self) -> Duration {
            Duration::ZERO
        }
        fn write_clipboard(&self, _: &str) {}
        fn read_clipboard(&self) -> Option<String> {
            None
        }
    }
    let share = ShareRequest {
        title: "Udostępnij".into(),
        text: "ż".into(),
        ..Default::default()
    };
    assert!(!Bare.share(&share));
    assert_eq!(Bare.fling_limits().min_velocity, 50.0);
    assert_eq!(Bare.fling_limits().max_velocity, 8000.0);
    struct BareWindow;
    impl PlatformWindow for BareWindow {
        fn content_size(&self) -> atrament_base::Size {
            atrament_base::Size {
                width: 10.0,
                height: 10.0,
            }
        }
        fn scale_factor(&self) -> f32 {
            1.0
        }
        fn request_frame(&mut self) {}
        fn present(&mut self, _: &atrament_scene::Scene, _: &mut atrament_scene::Atlas) {}
    }
    assert_eq!(BareWindow.appearance(), Appearance::default());
    assert_eq!(
        Appearance::default(),
        Appearance {
            dark: false,
            reduced_motion: false,
            high_contrast: false,
            text_scale: 1.0,
        }
    );
    assert_eq!(BareWindow.safe_area(), Edges::default());
}

/// Two boxes on white: a green one, and one blue or — lit — red with the pointing hand.
#[derive(Default)]
struct TwoBoxes {
    lit: bool,
}

impl Render for TwoBoxes {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut lit = div()
            .absolute()
            .left(50.0)
            .top(10.0)
            .size(20.0)
            .bg(if self.lit { RED } else { BLUE });
        if self.lit {
            lit = lit.cursor_pointer().aria_label("lit");
        }
        div()
            .size_full()
            .bg(WHITE)
            .child(div().absolute().left(10.0).top(10.0).size(20.0).bg(GREEN))
            .child(lit)
    }
}

// The element under a pointer that has not moved changes its cursor in a new frame: the
// platform's cursor follows (each frame's).
#[test]
fn cursor_follows_a_frame_under_a_still_pointer() {
    let mut h = Harness::new();
    let boxes = h.app.new_entity(|_| TwoBoxes::default());
    let tw = h.open(&boxes, 100.0, 50.0);
    tw.simulate_mouse_move(&mut h.app, pt(60.0, 20.0), None);
    assert_eq!(tw.cursor(), CursorStyle::Arrow);
    boxes.update(&mut h.app, |b, cx| {
        b.lit = true; // (lit: a pointing hand over it)
        cx.notify();
    });
    tw.settle(&mut h.app);
    assert_eq!(tw.cursor(), CursorStyle::PointingHand);
}

/// An outer box (60 px at 10, 10) and an inner one (20 px at 10, 10 inside it) hearing pinches.
#[derive(Default)]
struct Pinched {
    inner: Rc<RefCell<Vec<f32>>>,
    outer: Rc<RefCell<Vec<f32>>>,
    phases: Rc<RefCell<Vec<TouchPhase>>>,
    stop: Rc<Cell<bool>>,
}

impl Render for Pinched {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (inner, outer, phases, stop) = (
            self.inner.clone(),
            self.outer.clone(),
            self.phases.clone(),
            self.stop.clone(),
        );
        div().size_full().child(
            div()
                .absolute()
                .left(10.0)
                .top(10.0)
                .size(60.0)
                .on_pinch(move |e, _, _| outer.borrow_mut().push(e.scale))
                .child(div().absolute().left(10.0).top(10.0).size(20.0).on_pinch(
                    move |e, w, _| {
                        inner.borrow_mut().push(e.scale);
                        phases.borrow_mut().push(e.phase);
                        if stop.get() {
                            w.stop_propagation();
                        }
                    },
                )),
        )
    }
}

// A pinch (two fingers, a touchpad's) goes to the elements under its center, innermost first, as
// a wheel does: each step's scale relative to the one before, its phase; one stopping it keeps it
// from those around it; outside them nobody hears it.
#[test]
fn pinch_to_the_element_under_its_center() {
    let mut h = Harness::new();
    let p = Pinched::default();
    let (inner, outer, phases, stop) = (
        p.inner.clone(),
        p.outer.clone(),
        p.phases.clone(),
        p.stop.clone(),
    );
    let view = h.app.new_entity(move |_| p);
    let tw = h.open(&view, 100.0, 100.0);
    let pinch = |h: &mut Harness, at: f32, scale: f32, phase: TouchPhase| {
        tw.simulate_pinch(&mut h.app, pt(at, at), scale, phase, PointerKind::Touch)
    };
    pinch(&mut h, 30.0, 1.0, TouchPhase::Started);
    pinch(&mut h, 30.0, 1.25, TouchPhase::Moved);
    pinch(&mut h, 30.0, 1.0, TouchPhase::Ended);
    assert_eq!(*inner.borrow(), [1.0, 1.25, 1.0]);
    assert_eq!(
        *phases.borrow(),
        [TouchPhase::Started, TouchPhase::Moved, TouchPhase::Ended]
    );
    assert_eq!(*outer.borrow(), [1.0, 1.25, 1.0]);
    // Over the outer box only.
    pinch(&mut h, 60.0, 0.5, TouchPhase::Moved);
    assert_eq!(inner.borrow().len(), 3);
    assert_eq!(outer.borrow().last(), Some(&0.5));
    // Stopped by the inner one: the outer hears nothing.
    stop.set(true);
    pinch(&mut h, 30.0, 2.0, TouchPhase::Moved);
    assert_eq!(inner.borrow().last(), Some(&2.0));
    assert_eq!(outer.borrow().last(), Some(&0.5));
    // Outside both: nobody.
    pinch(&mut h, 90.0, 3.0, TouchPhase::Moved);
    assert_eq!(outer.borrow().last(), Some(&0.5));
}

/// A blue box, red while hovered, hearing pinches.
struct HoverBox;

impl Render for HoverBox {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(WHITE).child(
            div()
                .absolute()
                .left(10.0)
                .top(10.0)
                .size(40.0)
                .bg(BLUE)
                .hover(|s| s.background = Some(Background::solid(RED)))
                .on_pinch(|_, _, _| {}),
        )
    }
}

// Two fingers' pinch leaves no hover where it ended (a finger is over nothing, as after a tap); a
// touchpad's leaves it under the pointer, which is there.
#[test]
fn fingers_pinching_leave_no_hover() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|_| HoverBox);
    let tw = h.open(&view, 100.0, 100.0);
    let at = pt(30.0, 30.0);
    tw.simulate_pinch(&mut h.app, at, 1.0, TouchPhase::Started, PointerKind::Touch);
    tw.simulate_pinch(&mut h.app, at, 1.5, TouchPhase::Moved, PointerKind::Touch);
    tw.simulate_pinch(&mut h.app, at, 1.0, TouchPhase::Ended, PointerKind::Touch);
    tw.settle(&mut h.app);
    assert_eq!(tw.pixel(30, 30), Pixel::new(0, 0, 255, 255));
    // (A touchpad's.)
    tw.simulate_pinch(&mut h.app, at, 1.5, TouchPhase::Moved, PointerKind::Mouse);
    tw.settle(&mut h.app);
    assert_eq!(tw.pixel(30, 30), Pixel::new(255, 0, 0, 255));
}

/// A list that scrolls (50 × 50, ten rows of 20), a button that ignores wheels, and a box whose
/// wheel listener stops the wheel when asked.
struct WheelPlaces {
    scroll: ScrollHandle,
    stop: Rc<Cell<bool>>,
}

impl Render for WheelPlaces {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let stop = self.stop.clone();
        div()
            .size_full()
            .child(
                div()
                    .id("list")
                    .absolute()
                    .left(0.0)
                    .top(0.0)
                    .w(50.0)
                    .h(50.0)
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children((0..10).map(|i| {
                        div().h(20.0).flex_shrink_0().bg(if i % 2 == 1 {
                            rgb(0xeeeeee)
                        } else {
                            rgb(0xdddddd)
                        })
                    })),
            )
            .child(
                div()
                    .id("button")
                    .absolute()
                    .left(60.0)
                    .top(0.0)
                    .size(30.0)
                    .cursor_pointer()
                    .on_click(|_, _, _| {}),
            )
            .child(
                div()
                    .absolute()
                    .left(60.0)
                    .top(40.0)
                    .size(30.0)
                    .on_scroll_wheel(move |_, w, _| {
                        if stop.get() {
                            w.stop_propagation();
                        }
                    }),
            )
    }
}

// A wheel is the window's only when something used it — a container scrolled, a listener stopped
// it —, not because a hitbox is under the pointer: one nobody used goes on to what holds the
// window (the page around an embedded view scrolls). The same for a pinch.
#[test]
fn wheel_taken_only_when_used() {
    let mut h = Harness::new();
    let (scroll, stop) = (ScrollHandle::new(), Rc::new(Cell::new(false)));
    let view = h.app.new_entity({
        let (scroll, stop) = (scroll.clone(), stop.clone());
        move |_| WheelPlaces { scroll, stop }
    });
    let tw = h.open(&view, 100.0, 100.0);
    let wheel = |h: &mut Harness, x: f32, y: f32, dy: f32| {
        tw.simulate_scroll(&mut h.app, pt(x, y), pt(0.0, dy), Modifiers::NONE)
    };
    // Over a button (a hitbox) that does nothing with it: not taken.
    assert!(!wheel(&mut h, 75.0, 15.0, 40.0));
    // Over a list that scrolls: taken; at its end, not (the page around it may scroll on).
    let taken = wheel(&mut h, 25.0, 25.0, 1000.0);
    assert_eq!(scroll.offset().y, 150.0);
    assert!(taken);
    assert!(!wheel(&mut h, 25.0, 25.0, 40.0));
    // A listener's: taken when it stops it.
    assert!(!wheel(&mut h, 75.0, 55.0, 40.0));
    stop.set(true);
    assert!(wheel(&mut h, 75.0, 55.0, 40.0));
    // A pinch nobody stopped: not taken either.
    let at = pt(75.0, 15.0);
    assert!(!tw.simulate_pinch(&mut h.app, at, 1.5, TouchPhase::Moved, PointerKind::Touch));
    // A press over the button stays the window's (only a wheel and a pinch need a user).
    assert!(tw.simulate_mouse_down(&mut h.app, at, MouseButton::Left, Modifiers::NONE, 1));
}

/// A box with a hover listener only, one with a cursor only, one with a click, one with a mouse
/// down.
struct PressPlaces;

impl Render for PressPlaces {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let place = |x: f32, y: f32| div().absolute().left(x).top(y).size(30.0);
        div()
            .size_full()
            .child(place(0.0, 0.0).on_hover(|_, _, _| {}))
            .child(place(40.0, 0.0).cursor_pointer())
            .child(place(0.0, 40.0).id("click").on_click(|_, _, _| {}))
            .child(place(40.0, 40.0).on_mouse_down(MouseButton::Left, |_, _, _| {}))
    }
}

// A press is the window's where something takes presses — a click's element, a field, a scroll
// container —; over an element that only follows the pointer (a hover, a cursor) it is not, and
// goes on to what holds the window (a toast's body leaves the list under it clickable).
#[test]
fn press_taken_only_where_something_takes_it() {
    let mut h = Harness::new();
    let view = h.app.new_entity(|_| PressPlaces);
    let tw = h.open(&view, 100.0, 100.0);
    let (l, n) = (MouseButton::Left, Modifiers::NONE);
    let mut press = |x: f32, y: f32| {
        let taken = tw.simulate_mouse_down(&mut h.app, pt(x, y), l, n, 1);
        tw.simulate_mouse_up(&mut h.app, pt(x, y), l, n, 1);
        taken
    };
    assert!(!press(15.0, 15.0)); // (a hover only)
    assert!(!press(55.0, 15.0)); // (a cursor only)
    assert!(press(15.0, 55.0));
    assert!(press(55.0, 55.0));
    assert!(!press(90.0, 90.0)); // (nothing)
}
