//! winit's input method events, as text-input-v3 (Wayland) and IBus (X11) send them, into a
//! TextInput on the test platform: Polish diacritics composed, a composition withdrawn before its
//! commit, a cursor inside the preedit, a commit and a composition over a selection, the candidate
//! window following the caret, a key while composing, a password asking the input method for one.

use std::path::Path;
use std::rc::Rc;

use atrament_base::{Size, TextRange, pt};
use atrament_text::FontCollection;
use atrament_ui::platform::{InputPurpose, Selection};
use atrament_ui::testplatform::{TestPlatform, TestWindow};
use atrament_ui::textinput::{TextInput, TextInputOptions};
use atrament_ui::*;
use atrament_winit::ime::{apply_ime, ime_state};
use atrament_winit::keys::key_name;
use winit::event::Ime;

struct Form {
    field: Entity<TextInput>,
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
    app: App,
    tw: TestWindow,
    field: Entity<TextInput>,
    _platform: Rc<TestPlatform>,
}

fn harness(purpose: InputPurpose) -> H {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts");
    let mut fonts = FontCollection::new();
    fonts.add_font_file(dir.join("ui/BrulionInter-Regular.ttf"));
    let platform = TestPlatform::new();
    let mut app = App::new(platform.clone(), fonts);
    let form = app.new_entity(|cx| Form {
        field: cx.new_entity(|cx| {
            TextInput::new(
                cx,
                TextInputOptions {
                    purpose,
                    ..Default::default()
                },
            )
        }),
    });
    let field = form.read(&app).field.clone();
    let tw = platform.open_window(
        &mut app,
        Size {
            width: 300.0,
            height: 100.0,
        },
        1.0,
        form.view(),
    );
    tw.simulate_click(&mut app, pt(20.0, 20.0));
    H {
        app,
        tw,
        field,
        _platform: platform,
    }
}

impl H {
    fn ime(&mut self, e: Ime) {
        assert!(apply_ime(&mut self.app, self.tw.id, &e), "{e:?} not taken");
        self.tw.settle(&mut self.app);
    }
    fn text(&self) -> String {
        self.field.read(&self.app).text().to_string()
    }
}

fn preedit(s: &str, cursor: Option<(usize, usize)>) -> Ime {
    Ime::Preedit(s.into(), cursor)
}

#[test]
fn a_composition_and_its_commit() {
    let mut h = harness(InputPurpose::Text);
    h.ime(Ime::Enabled);
    // An input method composing "żółw" letter by letter, then committing it (text-input-v3 clears
    // the preedit before each commit).
    for (i, s) in ["ż", "żó", "żół", "żółw"].iter().enumerate() {
        h.ime(preedit(s, Some((s.len(), s.len()))));
        assert_eq!(h.text(), *s, "step {i}");
        assert_eq!(
            h.field.read(&h.app).marked_range(),
            Some(TextRange::new(0, s.len()))
        );
    }
    h.ime(preedit("", None));
    assert_eq!(h.text(), "");
    h.ime(Ime::Commit("żółw".into()));
    assert_eq!(h.text(), "żółw");
    assert!(h.field.read(&h.app).marked_range().is_none());
    assert_eq!(
        h.field.read(&h.app).selection(),
        Selection::caret("żółw".len())
    );
    // One undo step for the whole word.
    h.tw.simulate_keystrokes(&mut h.app, "ctrl-z");
    assert_eq!(h.text(), "");
}

#[test]
fn a_cursor_inside_the_preedit() {
    let mut h = harness(InputPurpose::Text);
    h.tw.simulate_typing(&mut h.app, "Gęś ");
    // A Japanese-style input method keeps its cursor inside the composition.
    h.ime(preedit("źdźbło", Some((2, 2))));
    assert_eq!(h.text(), "Gęś źdźbło");
    assert_eq!(
        h.field.read(&h.app).selection(),
        Selection::caret("Gęś ".len() + 2)
    );
    // A selection inside it (the segment being converted).
    h.ime(preedit("źdźbło", Some((0, 5))));
    assert_eq!(
        h.field.read(&h.app).selection(),
        Selection {
            anchor: "Gęś ".len(),
            focus: "Gęś ".len() + 5
        }
    );
    h.ime(preedit("", None));
    h.ime(Ime::Commit("źdźbło".into()));
    assert_eq!(h.text(), "Gęś źdźbło");
}

#[test]
fn withdrawn_and_disabled() {
    let mut h = harness(InputPurpose::Text);
    h.tw.simulate_typing(&mut h.app, "ab");
    h.ime(preedit("ć", Some((2, 2))));
    assert_eq!(h.text(), "abć");
    // Withdrawn: nothing left, no undo step either.
    h.ime(preedit("", None));
    assert_eq!(h.text(), "ab");
    h.tw.simulate_keystrokes(&mut h.app, "ctrl-z");
    assert_eq!(h.text(), "");
    h.tw.simulate_typing(&mut h.app, "ab");
    // The input method goes away while composing: the composition stays as text.
    h.ime(preedit("ę", Some((2, 2))));
    h.ime(Ime::Disabled);
    assert_eq!(h.text(), "abę");
    assert!(h.field.read(&h.app).marked_range().is_none());
}

#[test]
fn a_commit_over_a_selection() {
    let mut h = harness(InputPurpose::Text);
    h.tw.simulate_typing(&mut h.app, "Zażółć jaźń");
    // The last word selected: a commit replaces it.
    h.tw.simulate_keystrokes(&mut h.app, "shift-ctrl-left");
    let start = "Zażółć ".len();
    assert_eq!(
        h.field.read(&h.app).selection(),
        Selection {
            anchor: "Zażółć jaźń".len(),
            focus: start
        }
    );
    h.ime(Ime::Commit("gęś".into()));
    assert_eq!(h.text(), "Zażółć gęś");
    assert_eq!(
        h.field.read(&h.app).selection(),
        Selection::caret("Zażółć gęś".len())
    );
    // A composition started over a selection replaces it too, marked from the selection's start.
    h.tw.simulate_keystrokes(&mut h.app, "shift-ctrl-left");
    h.ime(preedit("ż", Some((2, 2))));
    assert_eq!(h.text(), "Zażółć ż");
    assert_eq!(
        h.field.read(&h.app).marked_range(),
        Some(TextRange::new(start, start + "ż".len()))
    );
    h.ime(preedit("", None));
    h.ime(Ime::Commit("żółw".into()));
    assert_eq!(h.text(), "Zażółć żółw");
    assert!(h.field.read(&h.app).marked_range().is_none());
}

#[test]
fn a_key_while_composing_commits_first() {
    let mut h = harness(InputPurpose::Text);
    h.tw.simulate_typing(&mut h.app, "za ");
    h.ime(preedit("kot", Some((3, 3))));
    h.tw.simulate_keystrokes(&mut h.app, "backspace");
    assert_eq!(h.text(), "za ko");
    assert!(h.field.read(&h.app).marked_range().is_none());
}

#[test]
fn the_candidate_window_follows_the_caret() {
    let mut h = harness(InputPurpose::Text);
    let start = ime_state(&mut h.app, h.tw.id);
    assert!(start.allowed);
    assert_eq!(start.purpose, InputPurpose::Text);
    let a = start.cursor_area.expect("the caret's place");
    h.ime(preedit("wwww", Some((4, 4))));
    let b = ime_state(&mut h.app, h.tw.id).cursor_area.unwrap();
    assert!(b.left() > a.left() + 20.0, "{a:?} → {b:?}");
    assert!((b.top() - a.top()).abs() < 0.5);
    // Nothing focused: no input method.
    h.app.update_window(h.tw.id, |w, _| w.blur());
    h.tw.settle(&mut h.app);
    assert!(!ime_state(&mut h.app, h.tw.id).allowed);
    assert!(!apply_ime(&mut h.app, h.tw.id, &Ime::Commit("x".into())));
}

#[test]
fn a_password_asks_for_one() {
    let mut h = harness(InputPurpose::Password);
    let s = ime_state(&mut h.app, h.tw.id);
    assert_eq!(s.purpose, InputPurpose::Password);
    assert_eq!(
        atrament_winit::ime::ime_purpose(s.purpose),
        winit::window::ImePurpose::Password
    );
    h.ime(Ime::Commit("hasło".into()));
    assert_eq!(h.text(), "hasło");
}

#[test]
fn dead_keys_type_through_the_keymap() {
    // A dead acute then "o": winit gives the dead key no text and "o" the text "ó" — typed as
    // the host turns them into keystrokes.
    let mut h = harness(InputPurpose::Text);
    for (key, text) in [
        (winit::keyboard::Key::Dead(Some('´')), None),
        (winit::keyboard::Key::Character("o".into()), Some("ó")),
        (winit::keyboard::Key::Character("ą".into()), Some("ą")),
    ] {
        let Some(k) =
            atrament_winit::keys::keystroke(&key, text, winit::keyboard::ModifiersState::empty())
        else {
            assert_eq!(key_name(&key), None);
            continue;
        };
        h.tw.simulate_input(
            &mut h.app,
            PlatformInput::KeyDown(KeyDownEvent {
                keystroke: k,
                is_repeat: false,
            }),
        );
    }
    assert_eq!(h.text(), "óą");
}
