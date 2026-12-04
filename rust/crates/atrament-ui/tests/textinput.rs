//! tst_atrament_textinput's cases in Rust (offsets in UTF-8 bytes): typing Polish text,
//! graphemes and words, selection with keys and the mouse, the clipboard and the primary
//! selection, a password, undo, the input method's composition (as winit's `Ime::Preedit` and
//! `Ime::Commit` reach it), Enter, the caret's blink and shapes, the IME's bounds, the caret kept
//! in view, a finger's drag, a styler, a read-only field, inline objects (one unit for the caret,
//! taking their own presses).

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use atrament_base::{Corners, Edges, Point, Rect, TRANSPARENT, TextRange, pt, rgb, rgba};
use atrament_scene::Background;
use atrament_ui::platform::{InputPurpose, Platform, Selection};
use atrament_ui::testplatform::{TestWindow, ms};
use atrament_ui::textinput::{
    CaretShape, Changed, SelectionChanged, Submitted, TextInput, TextInputOptions,
};
use atrament_ui::*;
use common::Harness;

struct Form {
    field: Entity<TextInput>,
    changes: u32,
    submitted: Vec<String>,
    _subs: Vec<Subscription>,
}

impl Form {
    fn new(cx: &mut Context<Form>, multiline: bool, purpose: InputPurpose) -> Form {
        let field = cx.new_entity(|cx| {
            TextInput::new(
                cx,
                TextInputOptions {
                    placeholder: "Szukaj".into(),
                    multiline,
                    purpose,
                    ..Default::default()
                },
            )
        });
        let subs = vec![
            cx.subscribe(&field, |f: &mut Form, _: &Changed, _| f.changes += 1),
            cx.subscribe(&field, |f: &mut Form, s: &Submitted, _| {
                f.submitted.push(s.text.clone())
            }),
        ];
        Form {
            field,
            changes: 0,
            submitted: Vec::new(),
            _subs: subs,
        }
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(10.0)
            .text_size(16.0)
            .font_family("Brulion Inter")
            .child(div().w(200.0).child(self.field.clone()))
    }
}

struct H {
    h: Harness,
    tw: TestWindow,
    form: Entity<Form>,
}

impl H {
    fn new() -> H {
        H::with(false, InputPurpose::Text)
    }
    fn with(multiline: bool, purpose: InputPurpose) -> H {
        let mut h = Harness::new();
        let form = h
            .app
            .new_entity(move |cx| Form::new(cx, multiline, purpose));
        let tw = h.open(&form, 300.0, 200.0);
        tw.simulate_click(&mut h.app, pt(20.0, 20.0)); // focus the field
        H { h, tw, form }
    }
    fn app(&mut self) -> &mut App {
        &mut self.h.app
    }
    fn field(&self) -> Entity<TextInput> {
        self.form.read(&self.h.app).field.clone()
    }
    fn input(&self) -> &TextInput {
        let id = self.form.read(&self.h.app).field.id();
        self.h.app.read_entity::<TextInput>(id).unwrap()
    }
    fn text(&self) -> String {
        self.input().text().to_string()
    }
    fn sel(&self) -> Selection {
        self.input().selection()
    }
    fn keys(&mut self, k: &str) {
        self.tw.clone().simulate_keystrokes(&mut self.h.app, k);
    }
    fn typing(&mut self, t: &str) {
        self.tw.clone().simulate_typing(&mut self.h.app, t);
    }
    fn commit(&mut self, t: &str) {
        assert!(self.tw.clone().simulate_commit(&mut self.h.app, t));
    }
    fn compose(&mut self, t: &str) {
        assert!(
            self.tw
                .clone()
                .simulate_composition(&mut self.h.app, t, None)
        );
    }
    fn handler<R>(
        &mut self,
        f: impl FnOnce(&mut dyn InputHandler, &mut Window, &mut App) -> R,
    ) -> Option<R> {
        let id = self.tw.id;
        let r = self.h.app.update_window(id, |w, cx| {
            let h = w.input_handler()?;
            let mut h = h.borrow_mut();
            Some(f(&mut *h, w, cx))
        });
        self.tw.settle(&mut self.h.app);
        r.flatten()
    }
    fn update(&mut self, f: impl FnOnce(&mut TextInput, &mut Context<TextInput>)) {
        let field = self.field();
        field.update(&mut self.h.app, f);
        self.tw.settle(&mut self.h.app);
    }
}

#[test]
fn types_polish_text() {
    let mut h = H::new();
    assert!(h.handler(|_, _, _| ()).is_some());
    h.typing("Zażółć gęślą jaźń");
    assert_eq!(h.text(), "Zażółć gęślą jaźń");
    assert_eq!(h.sel().focus, h.text().len());
    assert!(h.form.read(&h.h.app).changes >= 1);
}

#[test]
fn backspace_by_grapheme() {
    let mut h = H::new();
    // A family emoji (a ZWJ sequence) and an "a" with a combining ogonek go whole.
    h.commit("x👨\u{200d}👩\u{200d}👧a\u{0328}");
    h.keys("backspace");
    assert_eq!(h.text(), "x👨\u{200d}👩\u{200d}👧");
    h.keys("backspace");
    assert_eq!(h.text(), "x");
    h.keys("left delete");
    assert_eq!(h.text(), "");
    h.keys("backspace delete");
    assert_eq!(h.text(), "");
}

#[test]
fn word_movement_and_deletion() {
    let mut h = H::new();
    h.commit("ala ma kota");
    h.keys("ctrl-left");
    assert_eq!(h.sel().focus, 7);
    h.keys("ctrl-left ctrl-left");
    assert_eq!(h.sel().focus, 0);
    h.keys("ctrl-right");
    assert_eq!(h.sel().focus, 3);
    h.keys("end ctrl-backspace");
    assert_eq!(h.text(), "ala ma ");
    h.keys("home ctrl-delete");
    assert_eq!(h.text(), " ma ");
}

#[test]
fn shift_selects_and_typing_replaces() {
    let mut h = H::new();
    h.commit("żółty kot");
    h.keys("home shift-right shift-right shift-right");
    assert_eq!(h.sel().range(), TextRange::new(0, "żół".len()));
    h.typing("Ż");
    assert_eq!(h.text(), "Żty kot");
    h.keys("ctrl-a");
    assert_eq!(h.sel().range(), TextRange::new(0, "Żty kot".len()));
    h.keys("right");
    let end = "Żty kot".len();
    assert_eq!(h.sel().range(), TextRange::new(end, end));
}

#[test]
fn the_purpose_is_the_fields_own() {
    for purpose in [
        InputPurpose::Search,
        InputPurpose::Url,
        InputPurpose::Email,
        InputPurpose::Number,
    ] {
        let mut h = H::with(false, purpose);
        assert_eq!(h.handler(|ih, _, cx| ih.purpose(cx)), Some(purpose));
    }
    let mut lines = H::with(true, InputPurpose::Text);
    assert_eq!(
        lines.handler(|ih, _, cx| ih.purpose(cx)),
        Some(InputPurpose::Multiline)
    );
}

#[test]
fn clipboard_round_trip() {
    let mut h = H::new();
    h.commit("kopiuj mnie");
    h.keys("ctrl-a ctrl-c");
    assert_eq!(
        h.h.platform.read_clipboard().as_deref(),
        Some("kopiuj mnie")
    );
    h.keys("ctrl-x");
    assert_eq!(h.text(), "");
    h.keys("ctrl-v ctrl-v");
    assert_eq!(h.text(), "kopiuj mniekopiuj mnie");
    // A single-line field turns pasted line breaks into spaces.
    h.h.platform.write_clipboard("a\nb");
    h.keys("ctrl-a ctrl-v");
    assert_eq!(h.text(), "a b");
}

#[test]
fn selection_is_the_primary_selection() {
    let mut h = H::new();
    h.commit("zażółć gęślą jaźń");
    assert!(h.h.platform.read_primary_selection().is_none());
    h.keys("shift-left shift-left shift-left shift-left");
    assert_eq!(
        h.h.platform.read_primary_selection().as_deref(),
        Some("jaźń")
    );
    h.keys("right");
    assert_eq!(
        h.h.platform.read_primary_selection().as_deref(),
        Some("jaźń")
    );
    h.keys("ctrl-a");
    assert_eq!(
        h.h.platform.read_primary_selection().as_deref(),
        Some("zażółć gęślą jaźń")
    );
    let mut secret = H::with(false, InputPurpose::Password);
    secret.commit("sk-ant-tajne");
    secret.keys("ctrl-a");
    assert!(secret.h.platform.read_primary_selection().is_none());
}

#[test]
fn middle_click_pastes_the_primary_selection() {
    let mut h = H::new();
    h.commit("ab");
    h.h.platform.write_primary_selection("ść");
    let middle = |h: &mut H, x: f32| {
        h.tw.clone().simulate_click_with(
            &mut h.h.app,
            pt(x, 20.0),
            MouseButton::Middle,
            Modifiers::NONE,
            1,
        )
    };
    middle(&mut h, 200.0);
    assert_eq!(h.text(), "abść");
    assert_eq!(h.sel().focus, "abść".len());
    middle(&mut h, 11.0);
    assert_eq!(h.text(), "śćabść");
    h.typing("x");
    h.keys("ctrl-z");
    assert_eq!(h.text(), "śćabść");
    h.keys("ctrl-z");
    assert_eq!(h.text(), "abść");
    h.keys("end");
    h.compose("ż");
    middle(&mut h, 200.0);
    assert_eq!(h.text(), "abśćżść");
    assert_eq!(h.handler(|ih, _, cx| ih.marked_range(cx)), Some(None));
    h.update(|t, cx| t.set_read_only(true, cx));
    middle(&mut h, 200.0);
    assert_eq!(h.text(), "abśćżść");
}

#[test]
fn password_shown_as_dots_never_copied() {
    let mut h = H::with(false, InputPurpose::Password);
    h.commit("sk-ant-tajne");
    assert_eq!(h.text(), "sk-ant-tajne");
    // Every glyph drawn the same: the dot.
    let tiles: Vec<(u32, u32)> =
        h.h.window(&h.tw)
            .scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                atrament_scene::Primitive::MonochromeSprite(s) => {
                    Some((s.tile.x as u32, s.tile.y as u32))
                }
                _ => None,
            })
            .collect();
    assert_eq!(tiles.len(), 12);
    assert!(tiles.iter().all(|t| *t == tiles[0]));
    assert_eq!(
        h.handler(|ih, _, cx| ih.purpose(cx)),
        Some(InputPurpose::Password)
    );
    h.h.platform.write_clipboard("przedtem");
    h.keys("ctrl-a ctrl-c");
    assert_eq!(h.h.platform.read_clipboard().as_deref(), Some("przedtem"));
    h.keys("ctrl-x");
    assert_eq!(h.h.platform.read_clipboard().as_deref(), Some("przedtem"));
    assert_eq!(h.text(), "sk-ant-tajne");
    h.keys("backspace");
    assert_eq!(h.text(), "");
    // A password with Polish letters: the caret after each, the dots' offsets mapped back.
    h.commit("żółw");
    h.keys("left");
    assert_eq!(h.sel().focus, "żół".len());
    let caret = h
        .handler(|ih, _, cx| ih.bounds_for_range(TextRange::new(2, 2), cx))
        .flatten();
    let end = h
        .handler(|ih, _, cx| ih.bounds_for_range(TextRange::new(7, 7), cx))
        .flatten();
    assert!(caret.unwrap().left() < end.unwrap().left());
}

#[test]
fn undo_coalesces_typing() {
    let mut h = H::new();
    h.typing("abc");
    h.keys("left");
    h.typing("X");
    assert_eq!(h.text(), "abXc");
    h.keys("ctrl-z");
    assert_eq!(h.text(), "abc");
    h.keys("ctrl-z");
    assert_eq!(h.text(), "");
    h.keys("ctrl-shift-z");
    assert_eq!(h.text(), "abc");
    h.keys("ctrl-y");
    assert_eq!(h.text(), "abXc");
    h.keys("ctrl-y");
    assert_eq!(h.text(), "abXc");
}

#[test]
fn composition() {
    let mut h = H::new();
    h.typing("za");
    h.compose("ż");
    assert_eq!(h.text(), "zaż");
    assert_eq!(h.input().marked_range(), Some(TextRange::new(2, 4)));
    h.compose("żó");
    assert_eq!(h.text(), "zażó");
    h.commit("żółw");
    assert_eq!(h.text(), "zażółw");
    assert!(h.input().marked_range().is_none());
    h.compose("x");
    h.compose("");
    assert_eq!(h.text(), "zażółw");
    h.keys("ctrl-z");
    assert_eq!(h.text(), "za");
}

#[test]
fn composition_with_a_cursor_inside() {
    // winit's Ime::Preedit gives the composition and its cursor (bytes into it): the caret there.
    let mut h = H::new();
    h.typing("Ala ");
    let tw = h.tw.clone();
    tw.simulate_composition(h.app(), "źdźbło", Some(TextRange::new(2, 2)));
    assert_eq!(h.text(), "Ala źdźbło");
    assert_eq!(h.sel(), Selection::caret("Ala ".len() + 2));
    // A cursor inside a character is moved to its start.
    tw.simulate_composition(h.app(), "źdźbło", Some(TextRange::new(1, 1)));
    assert_eq!(h.sel(), Selection::caret("Ala ".len()));
    h.commit("źdźbło");
    assert_eq!(h.sel(), Selection::caret("Ala źdźbło".len()));
}

#[test]
fn key_while_composing_commits_first() {
    let mut h = H::new();
    h.typing("za ");
    h.compose("kot");
    assert_eq!(h.input().marked_range(), Some(TextRange::new(3, 6)));
    h.keys("backspace");
    assert_eq!(h.text(), "za ko");
    assert!(h.input().marked_range().is_none());
    h.compose("pies");
    assert_eq!(h.text(), "za kopies");
    h.keys("left");
    assert!(h.input().marked_range().is_none());
    assert_eq!(h.text(), "za kopies");
    assert_eq!(h.sel().focus, 8);
}

#[test]
fn enter_submits_or_breaks_lines() {
    {
        let mut h = H::new();
        h.typing("szukaj");
        h.keys("enter");
        assert_eq!(h.form.read(&h.h.app).submitted, ["szukaj"]);
        assert_eq!(h.text(), "szukaj");
    }
    {
        let mut h = H::with(true, InputPurpose::Text);
        h.typing("jeden");
        h.keys("enter");
        h.typing("dwa");
        assert_eq!(h.text(), "jeden\ndwa");
        h.keys("up");
        assert!(h.sel().focus <= 5);
        h.keys("down");
        assert!(h.sel().focus >= 6);
        h.keys("ctrl-enter");
        assert_eq!(h.form.read(&h.h.app).submitted.len(), 1);
    }
}

#[test]
fn mouse_selects_words() {
    let mut h = H::new();
    h.commit("ala ma kota");
    let tw = h.tw.clone();
    let (l, n) = (MouseButton::Left, Modifiers::NONE);
    tw.simulate_mouse_move(h.app(), pt(14.0, 20.0), None);
    tw.simulate_mouse_down(h.app(), pt(14.0, 20.0), l, n, 2);
    tw.simulate_mouse_up(h.app(), pt(14.0, 20.0), l, n, 2);
    assert_eq!(h.sel().range(), TextRange::new(0, 3));
    tw.simulate_mouse_down(h.app(), pt(14.0, 20.0), l, n, 3);
    tw.simulate_mouse_up(h.app(), pt(14.0, 20.0), l, n, 3);
    assert_eq!(h.sel().range(), TextRange::new(0, 11));
    tw.simulate_mouse_down(h.app(), pt(10.0, 20.0), l, n, 1);
    tw.simulate_mouse_move(h.app(), pt(290.0, 20.0), Some(l));
    tw.simulate_mouse_up(h.app(), pt(290.0, 20.0), l, n, 1);
    assert_eq!(h.sel().range(), TextRange::new(0, 11));
}

#[test]
fn caret_blinks_only_when_focused() {
    let mut h = H::new();
    assert!(h.input().caret_visible());
    let p = h.h.platform.clone();
    p.advance_clock(h.app(), ms(600));
    assert!(!h.input().caret_visible());
    p.advance_clock(h.app(), ms(530));
    assert!(h.input().caret_visible());
    h.typing("a");
    assert!(h.input().caret_visible());
    let tw = h.tw.clone();
    h.h.with_window(&tw, |w, _| w.blur());
    p.advance_clock(h.app(), ms(2000));
    assert_eq!(p.pending_timers(), 0);
}

#[test]
fn ime_bounds_follow_the_caret() {
    let mut h = H::new();
    let start = h
        .handler(|ih, _, cx| ih.bounds_for_range(TextRange::new(0, 0), cx))
        .flatten();
    h.typing("wwww");
    let end = h
        .handler(|ih, _, cx| ih.bounds_for_range(TextRange::new(4, 4), cx))
        .flatten();
    assert!(end.unwrap().left() > start.unwrap().left() + 20.0);
    assert_eq!(
        h.handler(|ih, _, cx| ih.text_for_range(TextRange::new(1, 3), cx))
            .as_deref(),
        Some("ww")
    );
    assert_eq!(h.handler(|ih, _, cx| ih.text_length(cx)), Some(4));
}

struct Tall {
    field: Entity<TextInput>,
    scroll: ScrollHandle,
}

impl Render for Tall {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .text_size(16.0)
            .font_family("Brulion Inter")
            .child(div().h(150.0).flex_shrink_0().child("Zażółć gęślą jaźń"))
            .child(div().w(200.0).flex_shrink_0().child(self.field.clone()))
            .child(div().h(300.0).flex_shrink_0())
    }
}

#[test]
fn caret_stays_in_view() {
    let mut h = Harness::new();
    let tall = h.app.new_entity(|cx| Tall {
        field: cx.new_entity(|cx| {
            TextInput::new(
                cx,
                TextInputOptions {
                    placeholder: "Notatka".into(),
                    multiline: true,
                    ..Default::default()
                },
            )
        }),
        scroll: ScrollHandle::new(),
    });
    let tw = h.open(&tall, 300.0, 200.0);
    assert!(tw.simulate_click(&mut h.app, pt(20.0, 160.0)));
    assert!(h.window(&tw).input_handler().is_some());
    let scroll = tall.read(&h.app).scroll.clone();
    assert_eq!(scroll.offset().y, 0.0);
    tw.resize(&mut h.app, atrament_base::size(300.0, 80.0));
    assert!(scroll.offset().y > 60.0, "{}", scroll.offset().y);
    let caret = h
        .with_window(&tw, |w, cx| {
            w.input_handler()
                .unwrap()
                .borrow_mut()
                .bounds_for_range(TextRange::new(0, 0), cx)
        })
        .unwrap();
    assert!(caret.top() >= 0.0 && caret.bottom() <= 80.0, "{caret:?}");
    scroll.set_offset(pt(0.0, 0.0));
    h.with_window(&tw, |w, _| w.refresh());
    assert_eq!(scroll.offset().y, 0.0);
    tw.simulate_typing(&mut h.app, "ą");
    assert!(scroll.offset().y > 60.0);
}

#[test]
fn finger_drags_no_selection() {
    let mut h = H::new();
    h.typing("Zażółć gęślą");
    let tw = h.tw.clone();
    tw.simulate_input(
        h.app(),
        PlatformInput::MouseDown(MouseDownEvent {
            position: pt(20.0, 20.0),
            pointer: PointerKind::Touch,
            ..Default::default()
        }),
    );
    assert!(h.sel().focus < 6);
    h.handler(|ih, w, cx| {
        ih.set_selection(
            Selection {
                anchor: 0,
                focus: 6,
            },
            w,
            cx,
        )
    });
    tw.simulate_input(
        h.app(),
        PlatformInput::MouseMove(MouseMoveEvent {
            position: pt(24.0, 21.0),
            pressed_button: Some(MouseButton::Left),
            pointer: PointerKind::Touch,
            ..Default::default()
        }),
    );
    assert_eq!(
        h.sel(),
        Selection {
            anchor: 0,
            focus: 6
        }
    );
    tw.simulate_input(
        h.app(),
        PlatformInput::MouseUp(MouseUpEvent {
            position: pt(24.0, 21.0),
            pointer: PointerKind::Touch,
            ..Default::default()
        }),
    );
    assert_eq!(
        h.sel(),
        Selection {
            anchor: 0,
            focus: 6
        }
    );
    let (l, n) = (MouseButton::Left, Modifiers::NONE);
    tw.simulate_mouse_down(h.app(), pt(20.0, 20.0), l, n, 1);
    tw.simulate_mouse_move(h.app(), pt(120.0, 20.0), Some(l));
    tw.simulate_mouse_up(h.app(), pt(120.0, 20.0), l, n, 1);
    assert_ne!(h.sel().anchor, h.sel().focus);
}

#[test]
fn styler_spans_and_selection_events() {
    let mut h = H::with(true, InputPurpose::Text);
    let asked = Rc::new(RefCell::new(0));
    let moved = Rc::new(RefCell::new(Vec::new()));
    let m = moved.clone();
    let field_id = h.field().id();
    let _sub = h
        .app()
        .subscribe::<SelectionChanged>(field_id, move |e, _| m.borrow_mut().push(e.selection));
    let a = asked.clone();
    h.update(move |t, cx| {
        t.set_styler(
            move |text| {
                *a.borrow_mut() += 1;
                text.char_indices()
                    .filter(|(_, c)| *c == 'ż')
                    .map(|(i, c)| TextSpan {
                        range: TextRange::new(i, i + c.len_utf8()),
                        style: TextStyleRefinement {
                            color: Some(rgb(0xff0000)),
                            ..Default::default()
                        },
                        object: None,
                    })
                    .collect()
            },
            cx,
        );
        t.set_colors(rgb(0x00ff00), rgba(0x0000ff40), cx);
    });
    h.typing("żżż");
    assert!(*asked.borrow() >= 1);
    let after = *asked.borrow();
    let tw = h.tw.clone();
    tw.draw(h.app());
    assert_eq!(*asked.borrow(), after);
    assert_eq!(h.input().spans().len(), 3);
    let red = (10..40).any(|y| (10..50).any(|x| tw.pixel(x, y).r > 180 && tw.pixel(x, y).g < 100));
    assert!(red);
    moved.borrow_mut().clear();
    h.keys("left");
    assert_eq!(moved.borrow().len(), 1);
    assert_eq!(moved.borrow()[0].focus, 4);
    h.keys("shift-left");
    let last = *moved.borrow().last().unwrap();
    assert_eq!((last.anchor, last.focus), (4, 2));
    assert_eq!(h.input().layout().unwrap().text(), "żżż");
    h.update(|t, cx| {
        t.clear_undo();
        t.undo(cx);
    });
    assert_eq!(h.text(), "żżż");
}

#[test]
fn caret_shapes() {
    let mut h = H::new();
    h.typing("Zażółć");
    h.update(|t, cx| t.set_selection(0, 0, cx));
    let bar = h.input().caret_box().unwrap();
    assert!(bar.width() > 0.0 && bar.width() < 2.0);
    let layout = h.input().layout().unwrap().clone();
    let z = layout.caret_x(1, atrament_text::CaretAffinity::Downstream)
        - layout.caret_x(0, atrament_text::CaretAffinity::Downstream);
    h.update(|t, cx| t.set_caret(CaretShape::Block, false, cx));
    let block = h.input().caret_box().unwrap();
    assert!((block.width() - z).abs() < 0.01, "{} vs {z}", block.width());
    assert!(block.height() > 10.0);
    h.update(|t, cx| t.set_caret(CaretShape::Underline, false, cx));
    let under = h.input().caret_box().unwrap();
    assert_eq!(under.height(), 2.0);
    assert!((under.width() - z).abs() < 0.01);
    // At the end: half an em wide.
    h.keys("end");
    let end = h.input().caret_box().unwrap();
    assert!((end.width() - 8.0).abs() < 0.01, "{}", end.width());
    // Something selected: no block or underline (the selection shows the place).
    h.keys("shift-left");
    assert!(h.input().caret_box().is_none());
    // Steady: no timer for it.
    let p = h.h.platform.clone();
    p.advance_clock(h.app(), ms(2000));
    assert!(h.input().caret_visible());
}

#[test]
fn read_only_field() {
    let mut h = H::new();
    h.typing("tylko do odczytu");
    h.update(|t, cx| t.set_read_only(true, cx));
    // No input handler: no input method; keys still move and select.
    assert!(h.handler(|_, _, _| ()).is_none());
    h.keys("backspace delete ctrl-x ctrl-v ctrl-z");
    assert_eq!(h.text(), "tylko do odczytu");
    h.keys("home shift-ctrl-right");
    assert_eq!(h.sel().range(), TextRange::new(0, 5));
    h.keys("ctrl-c");
    assert_eq!(h.h.platform.read_clipboard().as_deref(), Some("tylko"));
    h.typing("x");
    assert_eq!(h.text(), "tylko do odczytu");
}

#[test]
fn accessibility_of_a_text_input() {
    let mut h = H::new();
    h.typing("Zażółć");
    let tw = h.tw.clone();
    h.h.with_window(&tw, |w, _| w.set_accessibility_enabled(true));
    let tree = h.h.window(&tw).accessibility_tree();
    let field = tree
        .nodes()
        .iter()
        .find(|n| n.role == Role::TextInput)
        .expect("a text input");
    assert_eq!(field.name, "Szukaj");
    assert_eq!(field.value, "Zażółć");
    assert!(field.states.focused && field.states.editable && !field.states.multiline);
    assert_eq!(field.selection, Selection::caret("Zażółć".len()));
    let id = field.id;
    // A screen reader sets the text and selects in it.
    let mut set = AccessibilityActionRequest::new(AccessibilityAction::SetValue);
    set.text = "gęślą jaźń".into();
    assert!(h.h.with_window(&tw, |w, cx| w.perform_accessibility_action(id, &set, cx)));
    assert_eq!(h.text(), "gęślą jaźń");
    let mut select = AccessibilityActionRequest::new(AccessibilityAction::SetSelection);
    select.range = TextRange::new(0, "gęślą".len());
    assert!(h.h.with_window(&tw, |w, cx| w.perform_accessibility_action(id, &select, cx)));
    assert_eq!(h.input().selected_text(), "gęślą");
    let _ = Rect::default();
}

/// What an inline object in a field saw: its paints and presses, its last box.
#[derive(Default)]
struct ObjectLog {
    painted: u32,
    clicks: u32,
    right_clicks: u32,
    long_presses: u32,
    bounds: Rect,
}

/// An object over `from..to` (bytes) of a text at least `to` long: 30 × (12 + 4) px, green,
/// taking clicks and long presses.
fn object_styler(
    from: usize,
    to: usize,
    log: &Rc<RefCell<ObjectLog>>,
) -> impl Fn(&str) -> Vec<TextSpan> + 'static {
    let log = log.clone();
    move |text: &str| {
        if text.len() < to {
            return Vec::new();
        }
        let (paint, click, press) = (log.clone(), log.clone(), log.clone());
        vec![TextSpan {
            range: TextRange::new(from, to),
            style: TextStyleRefinement::default(),
            object: Some(InlineObject {
                size: InlineObjectSize {
                    width: 30.0,
                    ascent: 12.0,
                    descent: 4.0,
                    em: false,
                },
                paint: Some(Rc::new(
                    move |p: &InlineObjectPaint, w: &mut Window, _: &mut App| {
                        let mut log = paint.borrow_mut();
                        log.painted += 1;
                        log.bounds = p.bounds;
                        w.paint_quad(
                            p.bounds,
                            Some(Background::solid(rgb(0x00c000))),
                            Edges::default(),
                            TRANSPARENT,
                            Corners::default(),
                        );
                    },
                )),
                on_click: Some(Rc::new(
                    move |c: &ClickEvent, _: Rect, _: &mut Window, _: &mut App| {
                        let mut log = click.borrow_mut();
                        if c.up.button == MouseButton::Right {
                            log.right_clicks += 1;
                        } else {
                            log.clicks += 1;
                        }
                    },
                )),
                on_long_press: Some(Rc::new(
                    move |_: Point, _: Rect, _: &mut Window, _: &mut App| {
                        press.borrow_mut().long_presses += 1;
                    },
                )),
            }),
        }]
    }
}

// "ab" then an object over "⏰ jutro" (bytes 2..11; 2..9 in the C++'s UTF-16), then "cd".
const WITH_OBJECT: &str = "ab⏰ jutrocd";

#[test]
fn inline_objects_are_one_unit() {
    let mut h = H::new();
    let log = Rc::new(RefCell::new(ObjectLog::default()));
    h.typing(WITH_OBJECT);
    let styler = object_styler(2, 11, &log);
    h.update(move |t, cx| {
        t.set_styler(styler, cx);
        t.set_selection(2, 2, cx);
    });
    assert!(log.borrow().painted > 0);
    assert_eq!(log.borrow().bounds.width(), 30.0);
    // → over the object at once, ← back.
    h.keys("right");
    assert_eq!(h.sel().focus, 11);
    h.keys("left");
    assert_eq!(h.sel().focus, 2);
    // Shift+→ selects it whole.
    h.keys("shift-right");
    assert_eq!((h.sel().anchor, h.sel().focus), (2, 11));
    // Backspace after it removes it whole; Delete before it too.
    h.keys("right backspace");
    assert_eq!(h.text(), "abcd");
    h.update(|t, cx| {
        t.set_text(WITH_OBJECT, cx);
        t.set_selection(2, 2, cx);
    });
    h.keys("delete");
    assert_eq!(h.text(), "abcd");
}

#[test]
fn inline_objects_take_their_presses() {
    let mut h = H::new();
    let log = Rc::new(RefCell::new(ObjectLog::default()));
    h.typing(WITH_OBJECT);
    let styler = object_styler(2, 11, &log);
    h.update(move |t, cx| {
        t.set_styler(styler, cx);
        t.set_selection(13, 13, cx);
    });
    let b = log.borrow().bounds;
    let middle = pt(b.left() + b.width() / 2.0, b.top() + b.height() / 2.0);
    let tw = h.tw.clone();
    let (none, one) = (Modifiers::NONE, 1);
    // A click on the object is its own: the caret stays at the end.
    tw.simulate_click(h.app(), middle);
    assert_eq!(log.borrow().clicks, 1);
    assert_eq!(h.sel().focus, 13);
    tw.simulate_click_with(h.app(), middle, MouseButton::Right, none, one);
    assert_eq!(log.borrow().right_clicks, 1);
    assert_eq!(h.sel().focus, 13);
    // A press on it released elsewhere is no click.
    tw.simulate_mouse_down(h.app(), middle, MouseButton::Left, none, one);
    let beside = pt(b.right() + 40.0, middle.y);
    tw.simulate_mouse_up(h.app(), beside, MouseButton::Left, none, one);
    assert_eq!(log.borrow().clicks, 1);
    // Next to it the field's own: the caret goes there.
    tw.simulate_click(h.app(), pt(b.right() + 1.0, middle.y));
    assert_eq!(h.sel().focus, 11);
    // A finger held on it in the focused field: its long press, not the platform's selection.
    tw.simulate_touch_down(h.app(), middle, PointerKind::Touch);
    tw.advance(h.app(), ms(600));
    assert_eq!(log.borrow().long_presses, 1);
    tw.simulate_touch_up(h.app(), middle, PointerKind::Touch);
    assert_eq!(log.borrow().clicks, 1);
    assert_eq!(h.sel().focus, 11);
    // A tap on it: a click.
    tw.simulate_tap(h.app(), middle);
    tw.advance(h.app(), ms(200));
    assert_eq!(log.borrow().clicks, 2);
}
