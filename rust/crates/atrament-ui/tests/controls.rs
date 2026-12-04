//! tst_atrament_controls' cases in Rust: a switch, a check box, a segmented choice and a slider in
//! a view that keeps their values — their looks, clicks and keys, the slider's press, drag, steps
//! and ends, what screen readers are told and can do; the pure functions; the spinner with
//! reduced motion; a client-side title bar and the window's edges.

mod common;

use atrament_base::{Color, Point, Rect, pt, rgb};
use atrament_scene::Primitive;
use atrament_ui::controls::*;
use atrament_ui::platform::{Appearance, Decorations, ResizeEdge, TitleBarButtons, TitleButton};
use atrament_ui::testplatform::{TestWindow, ms};
use atrament_ui::*;
use common::{Harness, WHITE};

fn look() -> ControlLook {
    ControlLook {
        track_off: rgb(0x808080),
        track_on: rgb(0x0000ff),
        knob: rgb(0xffffff),
        band: rgb(0xe0e0e0),
        raised: rgb(0xffff00),
        rail: rgb(0xc0c0c0),
        fill: rgb(0xff0000),
        muted: rgb(0x00a000),
        ..ControlLook::default()
    }
}

struct View {
    on: bool,
    motion: bool,
    choice: usize,
    value: f32,
    value_text: Option<String>,
    toggles: u32,
    picks: u32,
    changes: u32,
    focus: [FocusHandle; 3],
}

impl Render for View {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look();
        div()
            .size_full()
            .flex_col()
            .gap(20.0)
            .p(20.0)
            .bg(WHITE)
            .font_family("Brulion Inter")
            .child(
                switch_control(
                    "wifi",
                    self.on,
                    "Synchronizacja w tle",
                    None,
                    cx.listener(|v: &mut View, on: &bool, _, cx| {
                        v.on = *on;
                        v.toggles += 1;
                        cx.notify();
                    }),
                    &l,
                )
                .track_focus(&self.focus[0]),
            )
            .child(
                segmented(
                    "theme",
                    &["Jasny", "Ciemny", "Systemowy"],
                    self.choice,
                    "Motyw",
                    cx.listener(|v: &mut View, to: &usize, _, cx| {
                        v.choice = *to;
                        v.picks += 1;
                        cx.notify();
                    }),
                    &l,
                    None,
                )
                .track_focus(&self.focus[1]),
            )
            .child(
                slider(
                    "size",
                    self.value,
                    0.0,
                    100.0,
                    5.0,
                    "Rozmiar tekstu",
                    cx.listener(|v: &mut View, to: &f32, _, cx| {
                        v.value = *to;
                        v.changes += 1;
                        cx.notify();
                    }),
                    &l,
                    self.value_text.as_deref(),
                )
                .track_focus(&self.focus[2]),
            )
            .child(switch_control(
                "motion",
                self.motion,
                "Ogranicz ruch",
                Some("Wyłącz animacje."),
                cx.listener(|v: &mut View, on: &bool, _, cx| {
                    v.motion = *on;
                    cx.notify();
                }),
                &l,
            ))
    }
}

struct H {
    h: Harness,
    tw: TestWindow,
    view: Entity<View>,
}

impl H {
    fn new() -> H {
        let mut h = Harness::new();
        let view = h.app.new_entity(|cx| View {
            on: false,
            motion: false,
            choice: 0,
            value: 40.0,
            value_text: None,
            toggles: 0,
            picks: 0,
            changes: 0,
            focus: [cx.focus_handle(), cx.focus_handle(), cx.focus_handle()],
        });
        let tw = h.open(&view, 400.0, 300.0);
        h.with_window(&tw, |w, _| w.set_accessibility_enabled(true));
        H { h, tw, view }
    }
    fn state(&self) -> &View {
        self.view.read(&self.h.app)
    }
    fn node(&self, role: Role, name: &str) -> AccessibilityNode {
        self.h
            .window(&self.tw)
            .accessibility_tree()
            .nodes()
            .iter()
            .find(|n| n.role == role && n.name.contains(name))
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "no {role:?} {name:?} in\n{}",
                    self.h.window(&self.tw).accessibility_tree().dump()
                )
            })
    }
    fn near(&self, c: Color, p: Point, d: i32) -> bool {
        let px = self.tw.pixel(p.x as i32, p.y as i32);
        ((c.r * 255.0) as i32 - px.r as i32).abs() <= d
            && ((c.g * 255.0) as i32 - px.g as i32).abs() <= d
            && ((c.b * 255.0) as i32 - px.b as i32).abs() <= d
    }
    fn any_in(&self, c: Color, r: Rect) -> bool {
        (r.top() as i32..r.bottom() as i32).any(|y| {
            (r.left() as i32..r.right() as i32)
                .any(|x| self.near(c, pt(x as f32 + 0.5, y as f32 + 0.5), 20))
        })
    }
    fn click(&mut self, p: Point) {
        self.tw.clone().simulate_click(&mut self.h.app, p);
    }
    fn keys(&mut self, k: &str) -> bool {
        self.tw.clone().simulate_keystrokes(&mut self.h.app, k)
    }
    fn act(&mut self, node: AccessNodeId, r: AccessibilityActionRequest) -> bool {
        let tw = self.tw.clone();
        self.h
            .with_window(&tw, |w, cx| w.perform_accessibility_action(node, &r, cx))
    }
}

#[test]
fn switch_toggles() {
    let mut h = H::new();
    let l = look();
    let sw = h.node(Role::Switch, "Synchronizacja");
    assert!(sw.states.checkable && !sw.states.checked);
    assert!(sw.has_action(AccessibilityAction::Click));
    let row = sw.bounds;
    assert!(h.any_in(
        l.track_off,
        Rect::from_ltrb(row.right() - 40.0, row.top(), row.right(), row.bottom())
    ));
    assert!(!h.any_in(l.track_on, row));
    h.click(row.center());
    assert_eq!(h.state().toggles, 1);
    assert!(h.state().on);
    let sw = h.node(Role::Switch, "Synchronizacja");
    assert!(sw.states.checked);
    assert!(h.any_in(l.track_on, sw.bounds));
    h.keys("space");
    assert!(!h.state().on);
    h.keys("enter");
    assert!(h.state().on);
    assert_eq!(h.state().toggles, 3);
    assert!(!h.keys("a"));
    assert_eq!(h.state().toggles, 3);
    let id = h.node(Role::Switch, "Synchronizacja").id;
    assert!(h.act(
        id,
        AccessibilityActionRequest::new(AccessibilityAction::Click)
    ));
    assert!(!h.state().on);
}

#[test]
fn switch_shows_its_state_beyond_colour() {
    let mut h = H::new();
    let l = look();
    let off = h.node(Role::Switch, "Synchronizacja").bounds;
    let marks = |h: &H, c: Color| -> Option<Rect> {
        h.h.window(&h.tw)
            .scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                Primitive::Path(path) if path.color == c && off.contains(path.bounds.center()) => {
                    Some(path.bounds)
                }
                _ => None,
            })
            .reduce(|a, b| a.united(&b))
    };
    let cross = marks(&h, l.track_off).expect("a cross");
    let knob_off = Rect::from_ltrb(
        off.right() - 32.0,
        off.center().y - 8.0,
        off.right() - 16.0,
        off.center().y + 8.0,
    );
    assert!(
        knob_off.contains(cross.origin) && knob_off.contains(cross.bottom_right()),
        "{cross:?}"
    );
    assert!((cross.width() - cross.height()).abs() < 1.0);
    assert!(h.near(l.knob, pt(off.right() - 34.0 + 4.5, off.center().y), 12));
    assert!(!h.near(l.knob, pt(off.right() - 4.5, off.center().y), 12));
    h.click(off.center());
    let check = marks(&h, l.track_on).expect("a check");
    assert!(check.width() > check.height() + 1.0);
    assert!(h.near(l.knob, pt(off.right() - 4.5, off.center().y), 12));
}

#[test]
fn switch_with_a_description() {
    let mut h = H::new();
    let l = look();
    let plain = h.node(Role::Switch, "Synchronizacja");
    let sw = h.node(Role::Switch, "Ogranicz ruch");
    assert_eq!(sw.name, "Ogranicz ruch");
    assert_eq!(sw.description, "Wyłącz animacje.");
    assert!(plain.description.is_empty());
    let row = sw.bounds;
    assert!(row.height() > plain.bounds.height() + 4.0);
    let text = Rect::from_ltrb(row.left(), row.top(), row.right() - 50.0, row.bottom());
    assert!(h.any_in(
        l.muted,
        Rect::from_ltrb(text.left(), text.center().y, text.right(), text.bottom())
    ));
    assert!(!h.any_in(
        l.muted,
        Rect::from_ltrb(text.left(), text.top(), text.right(), text.top() + 8.0)
    ));
    h.click(pt(text.left() + 10.0, text.bottom() - 6.0));
    assert!(h.state().motion);
}

#[test]
fn segmented_picks() {
    let mut h = H::new();
    let l = look();
    h.node(Role::TabList, "Motyw");
    let dark = h.node(Role::Tab, "Ciemny");
    assert!(!dark.states.selected);
    assert!(h.node(Role::Tab, "Jasny").states.selected);
    h.click(dark.bounds.center());
    assert_eq!(h.state().choice, 1);
    let dark = h.node(Role::Tab, "Ciemny");
    assert!(dark.states.selected);
    assert!(h.near(
        l.raised,
        pt(dark.bounds.left() + 6.0, dark.bounds.center().y),
        12
    ));
    let light = h.node(Role::Tab, "Jasny");
    assert!(h.near(
        l.band,
        pt(light.bounds.left() + 6.0, light.bounds.center().y),
        12
    ));
    h.keys("right");
    assert_eq!(h.state().choice, 2);
    let picks = h.state().picks;
    h.keys("right");
    assert_eq!(h.state().choice, 2);
    assert_eq!(h.state().picks, picks);
    h.keys("home");
    assert_eq!(h.state().choice, 0);
    h.keys("end");
    assert_eq!(h.state().choice, 2);
    h.keys("left");
    assert_eq!(h.state().choice, 1);
    assert!(h.keys("right"));
    assert!(!h.keys("a"));
    h.keys("left");
    let before = h.state().picks;
    let c = h.node(Role::Tab, "Ciemny").bounds.center();
    h.click(c);
    assert_eq!(h.state().picks, before);
}

#[test]
fn slider_press_drag_and_keys() {
    let mut h = H::new();
    let l = look();
    let track = h.node(Role::Slider, "Rozmiar").bounds;
    assert!(h.any_in(
        l.fill,
        Rect::from_ltrb(
            track.left(),
            track.top(),
            track.left() + track.width() * 0.3,
            track.bottom()
        )
    ));
    assert!(h.any_in(
        l.rail,
        Rect::from_ltrb(
            track.left() + track.width() * 0.6,
            track.top(),
            track.right() - 4.0,
            track.bottom()
        )
    ));
    assert!(!h.any_in(
        l.fill,
        Rect::from_ltrb(
            track.left() + track.width() * 0.6,
            track.top(),
            track.right() - 4.0,
            track.bottom()
        )
    ));
    let y = track.center().y;
    let at = |s: f32| pt(track.left() + track.width() * s, y);
    let tw = h.tw.clone();
    let (b, n) = (MouseButton::Left, Modifiers::NONE);
    tw.simulate_mouse_down(&mut h.h.app, at(0.26), b, n, 1);
    assert_eq!(h.state().value, 25.0);
    tw.simulate_mouse_move(&mut h.h.app, at(0.79), Some(b));
    assert_eq!(h.state().value, 80.0);
    tw.simulate_mouse_move(&mut h.h.app, pt(track.right() + 80.0, y + 40.0), Some(b));
    assert_eq!(h.state().value, 100.0);
    tw.simulate_mouse_up(&mut h.h.app, pt(track.right() + 80.0, y + 40.0), b, n, 1);
    tw.simulate_mouse_move(&mut h.h.app, at(0.5), None);
    assert_eq!(h.state().value, 100.0);
    tw.simulate_mouse_down(&mut h.h.app, at(0.6), b, n, 1);
    tw.simulate_mouse_up(&mut h.h.app, at(0.6), b, n, 1);
    assert_eq!(h.state().value, 60.0);
    tw.simulate_mouse_move(&mut h.h.app, at(0.9), Some(b));
    assert_eq!(h.state().value, 60.0);
    tw.simulate_mouse_up(&mut h.h.app, at(0.9), b, n, 1);
    assert!(!h.keys("a"));
    h.keys("left");
    assert_eq!(h.state().value, 55.0);
    h.keys("pagedown");
    assert_eq!(h.state().value, 5.0);
    h.keys("up right");
    assert_eq!(h.state().value, 15.0);
    h.keys("pageup pageup");
    assert_eq!(h.state().value, 100.0);
    h.keys("home");
    assert_eq!(h.state().value, 0.0);
    let changes = h.state().changes;
    h.keys("home");
    assert_eq!(h.state().changes, changes);
    h.keys("end");
    assert_eq!(h.state().value, 100.0);
}

#[test]
fn slider_for_screen_readers() {
    let mut h = H::new();
    let c = h.node(Role::Slider, "Rozmiar").bounds.center();
    h.tw.clone().simulate_mouse_move(&mut h.h.app, c, None);
    assert_eq!(h.state().changes, 0);
    let s = h.node(Role::Slider, "Rozmiar");
    let r = s.range.unwrap();
    assert_eq!((r.value, r.min, r.max, r.step), (40.0, 0.0, 100.0, 5.0));
    assert!(s.has_action(AccessibilityAction::Increment));
    assert!(h.act(
        s.id,
        AccessibilityActionRequest::new(AccessibilityAction::Increment)
    ));
    assert_eq!(h.state().value, 45.0);
    let id = h.node(Role::Slider, "Rozmiar").id;
    assert!(h.act(
        id,
        AccessibilityActionRequest::new(AccessibilityAction::Decrement)
    ));
    assert_eq!(h.state().value, 40.0);
    let mut set = AccessibilityActionRequest::new(AccessibilityAction::SetValue);
    set.number = 72.0;
    let id = h.node(Role::Slider, "Rozmiar").id;
    assert!(h.act(id, set));
    assert_eq!(h.state().value, 70.0);
    assert_eq!(h.node(Role::Slider, "Rozmiar").value_text, "70");
    let dump = h.h.window(&h.tw).accessibility_tree().dump();
    assert!(
        dump.contains("slider \"Rozmiar tekstu\" = 70 valueText=\"70\""),
        "{dump}"
    );
    h.view.update(&mut h.h.app, |v, cx| {
        v.value_text = Some("70 % — średni".into());
        cx.notify();
    });
    h.tw.settle(&mut h.h.app);
    assert_eq!(h.node(Role::Slider, "Rozmiar").value_text, "70 % — średni");
}

#[test]
fn check_box_toggles() {
    struct Box {
        checked: bool,
        asked: u32,
        focus: FocusHandle,
    }
    impl Render for Box {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(300.0)
                .h(100.0)
                .p(20.0)
                .bg(WHITE)
                .font_family("Brulion Inter")
                .child(
                    check_box(
                        "zadania",
                        self.checked,
                        "Zadania",
                        cx.listener(|b: &mut Box, on: &bool, _, cx| {
                            b.checked = *on;
                            b.asked += 1;
                            cx.notify();
                        }),
                        &look(),
                    )
                    .track_focus(&self.focus),
                )
        }
    }
    let mut h = Harness::new();
    let view = h.app.new_entity(|cx| Box {
        checked: false,
        asked: 0,
        focus: cx.focus_handle(),
    });
    let tw = h.open(&view, 300.0, 100.0);
    h.with_window(&tw, |w, _| w.set_accessibility_enabled(true));
    let node = |h: &Harness| {
        h.window(&tw)
            .accessibility_tree()
            .find_by(Role::CheckBox, "Zadania")
            .cloned()
            .unwrap()
    };
    let filled = |h: &Harness, r: Rect| {
        h.window(&tw).scene().primitives().iter().any(
            |p| matches!(p, Primitive::Quad(q) if q.background.color == look().track_on && r.contains(q.bounds.center())),
        )
    };
    assert!(node(&h).states.checkable && !node(&h).states.checked);
    assert!(!filled(&h, node(&h).bounds));
    let c = node(&h).bounds.center();
    tw.simulate_click(&mut h.app, c);
    assert_eq!(view.read(&h.app).asked, 1);
    assert!(node(&h).states.checked);
    assert!(filled(&h, node(&h).bounds));
    tw.simulate_keystrokes(&mut h.app, "space");
    assert!(!view.read(&h.app).checked);
    tw.simulate_keystrokes(&mut h.app, "enter");
    assert!(view.read(&h.app).checked);
    assert_eq!(view.read(&h.app).asked, 3);
}

#[test]
fn pure_functions() {
    for (v, s, e) in [
        (40.0, 5.0, "40"),
        (40.4, 5.0, "40"),
        (0.5, 0.1, "0.5"),
        (0.1 + 0.2, 0.1, "0.3"),
        (1.25, 0.25, "1.25"),
        (2.0, 0.25, "2"),
        (1.02, 0.0, "1.02"),
        (1.0 / 3.0, 0.0, "0.33"),
        (-2.5, 0.5, "-2.5"),
        (-0.001, 0.5, "0"),
        (1234567.0, 1.0, "1234567"),
        (0.125, 0.001, "0.125"),
        (0.12345, 0.00001, "0.123"),
    ] {
        assert_eq!(slider_value_text(v, s), e, "{v} {s}");
    }
    let track = Rect::from_ltrb(100.0, 0.0, 300.0, 20.0);
    for (x, min, max, step, e) in [
        (100.0, 0.0, 10.0, 1.0, 0.0),
        (20.0, 0.0, 10.0, 1.0, 0.0),
        (200.0, 0.0, 10.0, 1.0, 5.0),
        (213.0, 0.0, 10.0, 1.0, 6.0),
        (300.0, 0.0, 10.0, 1.0, 10.0),
        (900.0, 0.0, 10.0, 1.0, 10.0),
        (150.0, 12.0, 20.0, 2.0, 14.0),
        (150.0, 0.0, 1.0, 0.0, 0.25),
        (300.0, 0.0, 10.0, 3.0, 9.0),
    ] {
        assert_eq!(slider_value_at(x, track, min, max, step), e);
    }
    assert_eq!(
        slider_value_at(
            200.0,
            Rect::from_ltrb(200.0, 0.0, 200.0, 20.0),
            4.0,
            10.0,
            1.0
        ),
        4.0
    );
    for (k, v, s, e) in [
        ("left", 1.0, 0.5, 0.5),
        ("down", 1.0, 0.5, 0.5),
        ("right", 1.0, 0.5, 1.5),
        ("up", 1.0, 0.5, 1.5),
        ("pagedown", 1.8, 0.1, 0.8),
        ("pageup", 1.8, 0.1, 2.0),
        ("home", 1.3, 0.1, 0.0),
        ("end", 0.3, 0.1, 2.0),
        ("right", 1.0, 0.0, 1.02),
        ("left", 1.0, 0.0, 0.98),
    ] {
        let to = slider_after_key(k, v, 0.0, 2.0, s).unwrap();
        assert!((to - e).abs() < 1e-4, "{k}: {to}");
        assert_eq!(slider_after_key("a", v, 0.0, 2.0, s), None);
    }
    assert_eq!(slider_share(5.0, 0.0, 10.0), 0.5);
    assert_eq!(slider_share(-3.0, 0.0, 10.0), 0.0);
    assert_eq!(slider_share(13.0, 0.0, 10.0), 1.0);
    assert_eq!(slider_share(4.0, 4.0, 4.0), 0.0);
    for (k, sel, e) in [
        ("right", 0, Some(1)),
        ("right", 2, Some(2)),
        ("left", 2, Some(1)),
        ("left", 0, Some(0)),
        ("home", 2, Some(0)),
        ("end", 0, Some(2)),
        ("a", 1, None),
    ] {
        assert_eq!(segment_after_key(k, sel, 3), e);
    }
}

#[test]
fn spinner_stands_still_with_reduced_motion() {
    struct Spinning;
    impl Render for Spinning {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().bg(WHITE).child(
                canvas(|b, w, cx| {
                    let now = cx.platform().now();
                    paint_spinner(w, b.center(), 30.0, rgb(0x0000ff), now)
                })
                .size_full(),
            )
        }
    }
    let mut h = Harness::new();
    let v = h.app.new_entity(|_| Spinning);
    let tw = h.open(&v, 40.0, 40.0);
    let frame_after = |h: &mut Harness, by: u64| {
        h.platform.advance_clock(&mut h.app, ms(by));
        h.with_window(&tw, |w, _| w.refresh());
        tw.image().pixels
    };
    let first = frame_after(&mut h, 850 * 1000);
    assert_ne!(frame_after(&mut h, 283), first);
    assert_eq!(frame_after(&mut h, 850 - 283), first);
    tw.set_appearance(
        &mut h.app,
        Appearance {
            reduced_motion: true,
            ..Default::default()
        },
    );
    let still = frame_after(&mut h, 283);
    assert_eq!(still, first);
    assert_eq!(frame_after(&mut h, 100), still);
    let top = tw.pixel(20, 6);
    assert!(top.b > 200 && top.r < 60, "{top:?}");
}

struct ClientFrame {
    closes: u32,
}

impl Render for ClientFrame {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (buttons, maximized) = w.platform_window().map_or_else(Default::default, |p| {
            (p.title_bar_buttons(), p.is_maximized())
        });
        window_edges(
            div()
                .size_full()
                .flex_col()
                .bg(rgb(0xffffff))
                .font_family("Brulion Inter")
                .child(title_bar(
                    "titlebar",
                    "Brulion — Dziennik",
                    &buttons,
                    maximized,
                    cx.action_listener(|f: &mut ClientFrame, _, _| f.closes += 1),
                    &TitleBarWords::default(),
                    &ControlLook::default(),
                ))
                .child(div().flex_1()),
            6.0,
            12.0,
        )
    }
}

#[test]
fn title_bar_moves_maximizes_and_closes() {
    let mut h = Harness::new();
    let v = h.app.new_entity(|_| ClientFrame { closes: 0 });
    let tw = h.open(&v, 400.0, 300.0);
    tw.state().decorations = Decorations::Client;
    h.with_window(&tw, |w, _| w.set_accessibility_enabled(true));
    let tree = h.window(&tw).accessibility_tree();
    let close = tree.find_by(Role::Button, "Close").expect("close").bounds;
    let maximize = tree
        .find_by(Role::Button, "Maximize")
        .expect("maximize")
        .bounds;
    let minimize = tree
        .find_by(Role::Button, "Minimize")
        .expect("minimize")
        .bounds;
    assert!(minimize.left() < maximize.left() && maximize.left() < close.left());
    // A press on the bar moves the window; a double click maximizes it.
    tw.simulate_click(&mut h.app, pt(200.0, 23.0));
    assert_eq!(tw.state().moves, 1);
    tw.simulate_click_with(
        &mut h.app,
        pt(200.0, 23.0),
        MouseButton::Left,
        Modifiers::NONE,
        2,
    );
    assert!(tw.state().maximized);
    tw.settle(&mut h.app);
    assert!(
        h.window(&tw)
            .accessibility_tree()
            .find_by(Role::Button, "Restore")
            .is_some()
    );
    tw.simulate_click(&mut h.app, minimize.center());
    assert_eq!(tw.state().minimizes, 1);
    let moves = tw.state().moves;
    tw.simulate_click(&mut h.app, close.center());
    assert_eq!(v.read(&h.app).closes, 1);
    assert_eq!(tw.state().moves, moves, "a button's press moves nothing");
    // The edges resize.
    tw.simulate_click(&mut h.app, pt(399.0, 150.0));
    tw.simulate_click(&mut h.app, pt(2.0, 2.0));
    assert_eq!(tw.state().resizes, [ResizeEdge::Right, ResizeEdge::TopLeft]);
}

/// A window decorated by the app as tst_atrament_controls' FrameHarness: 600 × 400, its title
/// bar in Polish over the content, the window's edges around both; the platform's buttons and
/// maximized state read as it renders.
struct PolishFrame {
    closes: u32,
    title: String,
}

impl Render for PolishFrame {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (buttons, maximized) = w.platform_window().map_or_else(Default::default, |p| {
            (p.title_bar_buttons(), p.is_maximized())
        });
        window_edges(
            div()
                .size_full()
                .flex_col()
                .bg(rgb(0xffffff))
                .font_family("Brulion Inter")
                .child(title_bar(
                    "title",
                    &self.title,
                    &buttons,
                    maximized,
                    cx.action_listener(|f: &mut PolishFrame, _, _| f.closes += 1),
                    &TitleBarWords {
                        minimize: "Minimalizuj".into(),
                        maximize: "Maksymalizuj".into(),
                        restore: "Przywróć".into(),
                        close: "Zamknij".into(),
                    },
                    &ControlLook::default(),
                ))
                .child(div().flex_1()),
            6.0,
            12.0,
        )
    }
}

struct FrameH {
    h: Harness,
    tw: TestWindow,
    view: Entity<PolishFrame>,
}

impl FrameH {
    fn new(buttons: Option<TitleBarButtons>) -> FrameH {
        let mut h = Harness::new();
        let view = h.app.new_entity(|_| PolishFrame {
            closes: 0,
            title: "Brulion — Dziennik".into(),
        });
        let tw = h.open(&view, 600.0, 400.0);
        tw.state().decorations = Decorations::Client;
        if let Some(b) = buttons {
            tw.state().title_bar_buttons = b;
        }
        h.with_window(&tw, |w, _| {
            w.set_accessibility_enabled(true);
            w.refresh();
        });
        FrameH { h, tw, view }
    }
    fn node(&self, role: Role, name: &str) -> Option<AccessibilityNode> {
        self.h
            .window(&self.tw)
            .accessibility_tree()
            .find_by(role, name)
            .cloned()
    }
    fn click(&mut self, p: Point) {
        self.tw.clone().simulate_click(&mut self.h.app, p);
    }
}

/// The buttons the platform asks for, on its sides (GNOME's default: close alone at the right;
/// another layout: close at the left); a button's click does its own and never moves the window.
#[test]
fn title_bar_buttons_where_the_platform_puts_them() {
    use TitleButton as B;
    let mut h = FrameH::new(Some(TitleBarButtons {
        leading: vec![],
        trailing: vec![B::Close],
    }));
    assert!(h.node(Role::Button, "Minimalizuj").is_none());
    let close = h.node(Role::Button, "Zamknij").expect("close");
    assert!(close.bounds.left() > 500.0);
    h.click(close.bounds.center());
    assert_eq!(h.view.read(&h.h.app).closes, 1);
    assert_eq!(h.tw.state().moves, 0);

    let mut left = FrameH::new(Some(TitleBarButtons {
        leading: vec![B::Close, B::Minimize],
        trailing: vec![B::Maximize],
    }));
    let left_close = left.node(Role::Button, "Zamknij").expect("close");
    let minimize = left.node(Role::Button, "Minimalizuj").expect("minimize");
    let maximize = left.node(Role::Button, "Maksymalizuj").expect("maximize");
    assert!(left_close.bounds.right() < 100.0 && left_close.bounds.left() < minimize.bounds.left());
    assert!(maximize.bounds.left() > 500.0);
    let l = ControlLook::default();
    assert_eq!(left_close.bounds.left(), l.title_bar_padding);
    assert_eq!(
        minimize.bounds.left() - left_close.bounds.right(),
        l.title_button_gap
    );
    assert_eq!(maximize.bounds.right(), 600.0 - l.title_bar_padding);
    assert_eq!(maximize.bounds.width(), l.title_button_size);
    left.click(minimize.bounds.center());
    assert_eq!(left.tw.state().minimizes, 1);
    left.click(maximize.bounds.center());
    assert!(left.tw.state().maximized);
    assert_eq!(left.tw.state().moves, 0);
}

/// Each button's glyph where it belongs: minimize a line low in its round, maximize a square,
/// restore two, close a cross (both strokes), in the text's colour on the button's ground.
#[test]
fn title_bar_glyphs_drawn() {
    // (The darkest of a 3 × 3 patch at a share of the button: the strokes are 1.4 px wide.)
    let inked = |tw: &TestWindow, b: Rect, x: f32, y: f32| {
        let mut darkest = 255;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let p = tw.pixel(
                    (b.left() + b.width() * x) as i32 + dx,
                    (b.top() + b.height() * y) as i32 + dy,
                );
                darkest = darkest.min(p.g as i32);
            }
        }
        darkest < 0xb0
    };
    use TitleButton as B;
    let mut h = FrameH::new(Some(TitleBarButtons {
        leading: vec![B::Close, B::Minimize],
        trailing: vec![B::Maximize],
    }));
    let close = h.node(Role::Button, "Zamknij").expect("close").bounds;
    let minimize = h
        .node(Role::Button, "Minimalizuj")
        .expect("minimize")
        .bounds;
    let maximize = h
        .node(Role::Button, "Maksymalizuj")
        .expect("maximize")
        .bounds;
    let tw = &h.tw;
    assert!(inked(tw, close, 0.41, 0.41) && inked(tw, close, 0.59, 0.41)); // both strokes
    assert!(inked(tw, close, 0.41, 0.59) && inked(tw, close, 0.59, 0.59));
    assert!(!inked(tw, close, 0.5, 0.2));
    assert!(inked(tw, minimize, 0.4, 0.62) && inked(tw, minimize, 0.6, 0.62));
    assert!(!inked(tw, minimize, 0.5, 0.4));
    assert!(inked(tw, maximize, 0.34, 0.5) && inked(tw, maximize, 0.66, 0.5)); // its sides
    assert!(inked(tw, maximize, 0.5, 0.34) && inked(tw, maximize, 0.5, 0.66));
    assert!(!inked(tw, maximize, 0.5, 0.5));
    h.tw.state().maximized = true;
    let tw = h.tw.clone();
    h.h.with_window(&tw, |w, _| w.refresh());
    let restore = h.node(Role::Button, "Przywróć").expect("restore").bounds;
    assert!(inked(&h.tw, restore, 0.58, 0.26)); // the back square's top (above maximize's)
    assert!(inked(&h.tw, restore, 0.42, 0.74)); // the front square's bottom (below maximize's)
    assert!(!inked(&h.tw, restore, 0.84, 0.84));
}

/// A title too long for the bar is cut (ending with "…") before the buttons, which stay in place.
#[test]
fn long_title_leaves_the_buttons() {
    let mut h = FrameH::new(None);
    h.view.update(&mut h.h.app, |f, cx| {
        f.title = format!("{} — Brulion", "ż".repeat(80));
        cx.notify();
    });
    h.tw.settle(&mut h.h.app);
    let l = ControlLook::default();
    let minimize = h
        .node(Role::Button, "Minimalizuj")
        .expect("minimize")
        .bounds;
    let close = h.node(Role::Button, "Zamknij").expect("close").bounds;
    assert_eq!(close.right(), 600.0 - l.title_bar_padding);
    // Nothing of the title drawn in the gap before the first button.
    let y = minimize.center().y;
    let mut x = minimize.left() - l.title_gap + 2.0;
    while x < minimize.left() - 1.0 {
        assert!(h.tw.pixel(x as i32, y as i32).g > 0xe0, "{x}");
        x += 1.0;
    }
}

/// A switch's and a check box's row as BSwitch's and BCheckBox's: at least 28 px tall, a
/// finger's touch target on touch UIs (44).
#[test]
fn rows_a_touch_target_on_touch() {
    struct ToggleRows {
        touch: bool,
    }
    impl Render for ToggleRows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let l = ControlLook {
                touch: self.touch,
                ..look()
            };
            div()
                .size_full()
                .flex_col()
                .items_start()
                .font_family("Brulion Inter")
                .child(switch_control(
                    "s",
                    false,
                    "Przełącznik",
                    None,
                    |_, _, _| {},
                    &l,
                ))
                .child(check_box("c", false, "Pole wyboru", |_, _, _| {}, &l))
        }
    }
    for touch in [false, true] {
        let mut h = Harness::new();
        let rows = h.app.new_entity(|_| ToggleRows { touch });
        let tw = h.open(&rows, 300.0, 200.0);
        h.with_window(&tw, |w, _| w.set_accessibility_enabled(true));
        let expected = if touch { 44.0 } else { 28.0 };
        let mut found = 0;
        for n in h.window(&tw).accessibility_tree().nodes() {
            if n.role == Role::Switch || n.role == Role::CheckBox {
                found += 1;
                assert_eq!(n.bounds.height(), expected, "touch {touch}");
            }
        }
        assert_eq!(found, 2);
    }
}

/// Icons before the segments' words: one segment without an icon, a click on an icon picks its
/// segment.
#[test]
fn segment_icons() {
    struct Icons {
        picked: Option<usize>,
    }
    impl Render for Icons {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let icon = |i: usize| -> Option<AnyElement> {
                (i != 2).then(|| {
                    div()
                        .size(14.0)
                        .bg(rgb(if i == 0 { 0x00ff00 } else { 0xff00ff }))
                        .into_any()
                })
            };
            div()
                .w(400.0)
                .h(100.0)
                .p(20.0)
                .bg(WHITE)
                .font_family("Brulion Inter")
                .child(segmented(
                    "theme",
                    &["System", "Jasny", "Ciemny"],
                    0,
                    "Motyw",
                    cx.listener(|v: &mut Icons, to: &usize, _, _| v.picked = Some(*to)),
                    &look(),
                    Some(&icon),
                ))
        }
    }
    let mut h = Harness::new();
    let view = h.app.new_entity(|_| Icons { picked: None });
    let tw = h.open(&view, 400.0, 100.0);
    h.with_window(&tw, |w, _| w.set_accessibility_enabled(true));
    let tab = |h: &Harness, name: &str| {
        h.window(&tw)
            .accessibility_tree()
            .find_by(Role::Tab, name)
            .expect("the tab")
            .bounds
    };
    let icon_in = |h: &Harness, c: Color, r: Rect| {
        h.window(&tw)
            .scene()
            .primitives()
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) if q.background.color == c && r.contains(q.bounds.center()) => {
                    Some(q.bounds)
                }
                _ => None,
            })
            .unwrap_or_default()
    };
    let (system, light, dark) = (tab(&h, "System"), tab(&h, "Jasny"), tab(&h, "Ciemny"));
    let system_icon = icon_in(&h, rgb(0x00ff00), system);
    assert!(system_icon.width() > 13.0);
    assert!(icon_in(&h, rgb(0xff00ff), light).width() > 13.0);
    assert_eq!(icon_in(&h, rgb(0x00ff00), dark).width(), 0.0);
    assert_eq!(icon_in(&h, rgb(0xff00ff), dark).width(), 0.0);
    // (Before the word: the icon in the segment's left half.)
    assert!(system_icon.center().x < system.center().x);
    let at = icon_in(&h, rgb(0xff00ff), light).center();
    tw.simulate_click(&mut h.app, at);
    assert_eq!(view.read(&h.app).picked, Some(1));
}

/// A press on the window's edge or corner starts the system's resize from there.
#[test]
fn window_edges_resize() {
    use ResizeEdge as E;
    let mut h = FrameH::new(None);
    // (Half a px in from the window's sides: an edge or a corner moved in by one would miss it;
    // 14 px along the top: past the 12 px corner, the top edge.)
    let presses = [
        (pt(0.5, 200.0), E::Left),
        (pt(599.5, 200.0), E::Right),
        (pt(300.0, 399.5), E::Bottom),
        (pt(300.0, 0.5), E::Top),
        (pt(0.5, 0.5), E::TopLeft),
        (pt(599.5, 399.5), E::BottomRight),
        (pt(599.5, 0.5), E::TopRight),
        (pt(0.5, 399.5), E::BottomLeft),
        (pt(14.0, 0.5), E::Top),
        (pt(11.0, 5.0), E::TopLeft),
        (pt(5.5, 200.0), E::Left),
    ];
    let tw = h.tw.clone();
    let none = Modifiers::NONE;
    for (at, edge) in presses {
        tw.simulate_mouse_down(&mut h.h.app, at, MouseButton::Left, none, 1);
        tw.simulate_mouse_up(&mut h.h.app, at, MouseButton::Left, none, 1);
        assert_eq!(tw.state().resizes.last(), Some(&edge), "{at:?}");
    }
    assert_eq!(tw.state().resizes.len(), 11);
    // (Inside the 6 px edge's end: the content's.)
    tw.simulate_mouse_down(&mut h.h.app, pt(6.5, 200.0), MouseButton::Left, none, 1);
    assert_eq!(tw.state().resizes.len(), 11);
    assert_eq!(tw.state().moves, 0); // (the edge over the title bar is the edge's)
}
