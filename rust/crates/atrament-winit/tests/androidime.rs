//! The Android host's input method (`androidime`), natively: an `Editable` that behaves as
//! Android's BaseInputConnection does in full-editor mode (what AtramentInputConnection.java
//! extends) drives a real TextInput through `apply_edit`, and `take_mirror` + `sync` say what the
//! editable must be told after each turn — nothing while the input method types, a restart when
//! the app changed the text. Polish compositions, Gboard's autocorrection (a composing region
//! set over a word, then a commit; a delete before the caret, then a commit, in one batch), a
//! single-line field refusing a line break, the window around the caret in a long text,
//! malformed offsets. Offsets are UTF-8 bytes (the Java side converts UTF-16 at the edge).

use std::path::Path;

use atrament_base::{Size, TextRange};
use atrament_text::FontCollection;
use atrament_ui::platform::{InputPurpose, Selection};
use atrament_ui::testplatform::{TestPlatform, TestWindow};
use atrament_ui::textinput::{TextInput, TextInputOptions};
use atrament_ui::*;
use atrament_winit::androidime::*;

struct Form {
    field: Entity<TextInput>,
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(10.0)
            .text_size(16.0)
            .child(div().w(300.0).child(self.field.clone()))
    }
}

fn fonts() -> FontCollection {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts");
    let mut f = FontCollection::new();
    f.add_font_file(dir.join("ui/BrulionInter-Regular.ttf"));
    f
}

/// Android's editable in full-editor mode: the text, the selection and the composing region,
/// changed as BaseInputConnection changes them (in bytes here).
#[derive(Clone, Debug)]
struct Editable {
    text: String,
    sel: (usize, usize),
    composing: Option<(usize, usize)>,
}

impl Editable {
    fn from(m: &ImeMirror) -> Editable {
        Editable {
            text: m.text.clone(),
            sel: m.selection,
            composing: m.composing,
        }
    }
    /// BaseInputConnection.replaceText: the composing region (else the selection) replaced, the
    /// caret after it (newCursorPosition 1), the text composing or not.
    fn replace(&mut self, text: &str, composing: bool) {
        let (a, b) = self
            .composing
            .unwrap_or((self.sel.0.min(self.sel.1), self.sel.0.max(self.sel.1)));
        self.text.replace_range(a..b, text);
        self.composing = (composing && !text.is_empty()).then_some((a, a + text.len()));
        self.sel = (a + text.len(), a + text.len());
    }
    fn set_composing_text(&mut self, text: &str) {
        self.replace(text, true);
    }
    fn commit_text(&mut self, text: &str) {
        self.replace(text, false);
    }
    fn set_composing_region(&mut self, a: usize, b: usize) {
        self.composing = (a < b).then_some((a, b));
    }
    fn finish_composing_text(&mut self) {
        self.composing = None;
    }
    /// Bytes before the selection's start and after its end.
    fn delete_surrounding_text(&mut self, before: usize, after: usize) {
        let (s, e) = (self.sel.0.min(self.sel.1), self.sel.0.max(self.sel.1));
        let tail = (e + after).min(self.text.len());
        self.text.replace_range(e..tail, "");
        let head = s.saturating_sub(before);
        self.text.replace_range(head..s, "");
        let shift = |x: usize| {
            if x >= s { x - (s - head) } else { x.min(head) }
        };
        self.sel = (shift(self.sel.0), shift(self.sel.1));
        self.composing = self.composing.and_then(|(a, b)| {
            let (a, b) = (shift(a), shift(b));
            (a < b).then_some((a, b))
        });
    }
    fn set_selection(&mut self, a: usize, b: usize) {
        self.sel = (a, b);
    }
}

struct H {
    _platform: std::rc::Rc<TestPlatform>,
    app: App,
    tw: TestWindow,
    form: Entity<Form>,
    /// What the Java editable holds (the last told or edited).
    told: Option<ImeMirror>,
    radius: usize,
}

impl H {
    fn new(options: TextInputOptions, radius: usize) -> H {
        let platform = TestPlatform::new();
        let mut app = App::new(platform.clone(), fonts());
        let form = app.new_entity(|cx| Form {
            field: cx.new_entity(|cx| TextInput::new(cx, options)),
        });
        let tw = platform.open_window(
            &mut app,
            Size {
                width: 400.0,
                height: 100.0,
            },
            1.0,
            form.view(),
        );
        let mut h = H {
            _platform: platform,
            app,
            tw,
            form,
            told: None,
            radius,
        };
        h.tw.simulate_click(&mut h.app, atrament_base::pt(20.0, 20.0));
        h
    }
    fn text(&self) -> String {
        self.form
            .read(&self.app)
            .field
            .read(&self.app)
            .text()
            .to_string()
    }
    fn marked(&self) -> Option<TextRange> {
        self.form
            .read(&self.app)
            .field
            .read(&self.app)
            .marked_range()
    }
    fn selection(&self) -> Selection {
        self.form.read(&self.app).field.read(&self.app).selection()
    }
    /// The host's turn: the field taken, compared with what the editable holds.
    fn turn(&mut self) -> ImeSync {
        let (told, radius) = (self.told.clone(), self.radius);
        let now = self
            .app
            .update_window(self.tw.id, |w, cx| {
                take_mirror(w, cx, told.as_ref(), radius)
            })
            .flatten();
        let s = sync(self.told.as_ref(), now.as_ref());
        self.told = now;
        s
    }
    /// The editable as the input method finds it (after a turn).
    fn editable(&mut self) -> Editable {
        if self.told.is_none() {
            self.turn();
        }
        Editable::from(self.told.as_ref().expect("a field"))
    }
    /// The input method's edit of the editable reaches the app (`nativeEdited`), then the app's
    /// turn: what the editable must be told.
    fn edited(&mut self, e: &Editable) -> ImeSync {
        let before = self.told.clone().expect("a field");
        let after = before.edited(&e.text, e.sel, e.composing);
        let (b, a) = (before.clone(), after.clone());
        self.app
            .update_window(self.tw.id, move |w, cx| apply_edit(w, cx, &b, &a))
            .expect("the window");
        self.tw.settle(&mut self.app);
        self.told = Some(after);
        self.turn()
    }
}

fn polish() -> TextInputOptions {
    TextInputOptions::default()
}

/// Gboard composes a word letter by letter, then commits it with a space: each edit lands in the
/// field as the composition, and the editable is never told anything back (no restart).
#[test]
fn composing_polish_word_letter_by_letter() {
    let mut h = H::new(polish(), 1000);
    assert!(
        matches!(h.turn(), ImeSync::Restart(m) if m.text.is_empty()),
        "the first turn tells the empty field"
    );
    let mut e = h.editable();
    let word = "zażółć";
    let mut typed = String::new();
    for c in word.chars() {
        typed.push(c);
        e.set_composing_text(&typed);
        assert_eq!(h.edited(&e), ImeSync::None, "after {typed:?}");
        assert_eq!(h.text(), typed);
        assert_eq!(h.marked(), Some(TextRange::new(0, typed.len())));
    }
    e.commit_text("zażółć ");
    assert_eq!(h.edited(&e), ImeSync::None);
    assert_eq!(h.text(), "zażółć ");
    assert_eq!(h.marked(), None);
    assert_eq!(h.selection(), Selection::caret("zażółć ".len()));
    // The next word.
    e.set_composing_text("gęś");
    h.edited(&e);
    e.set_composing_text("gęślą");
    assert_eq!(h.edited(&e), ImeSync::None);
    assert_eq!(h.text(), "zażółć gęślą");
    let start = "zażółć ".len();
    assert_eq!(
        h.marked(),
        Some(TextRange::new(start, start + "gęślą".len()))
    );
    // Finished as it is (the keyboard hidden, the field left).
    e.finish_composing_text();
    assert_eq!(h.edited(&e), ImeSync::None);
    assert_eq!(h.marked(), None);
    assert_eq!(h.text(), "zażółć gęślą");
}

/// Autocorrection: Gboard sets a composing region over a typed word, then commits the
/// correction in its place; or deletes before the caret and commits, in one batch.
#[test]
fn autocorrection_replaces_the_word() {
    let mut h = H::new(polish(), 1000);
    h.tw.simulate_typing(&mut h.app, "Zazolc gesla");
    assert!(matches!(h.turn(), ImeSync::Restart(_)), "the app typed");
    let mut e = h.editable();
    e.set_composing_region(7, 12);
    assert_eq!(h.edited(&e), ImeSync::None);
    assert_eq!(h.marked(), Some(TextRange::new(7, 12)));
    e.commit_text("gęślą");
    assert_eq!(h.edited(&e), ImeSync::None);
    assert_eq!(h.text(), "Zazolc gęślą");
    assert_eq!(h.marked(), None);
    // A batch: delete "Zazolc" (with the caret after it), commit "Zażółć".
    e.set_selection(6, 6);
    assert_eq!(h.edited(&e), ImeSync::None);
    assert_eq!(h.selection(), Selection::caret(6));
    e.delete_surrounding_text(6, 0);
    e.commit_text("Zażółć");
    assert_eq!(h.edited(&e), ImeSync::None);
    assert_eq!(h.text(), "Zażółć gęślą");
    assert_eq!(h.selection(), Selection::caret("Zażółć".len()));
}

/// A deletion through the input method (Backspace on a soft keyboard: deleteSurroundingText),
/// a selection replaced by a commit.
#[test]
fn deletes_and_selection_replaced() {
    let mut h = H::new(polish(), 1000);
    h.tw.simulate_typing(&mut h.app, "jaźń");
    h.turn();
    let mut e = h.editable();
    e.delete_surrounding_text("ń".len(), 0);
    assert_eq!(h.edited(&e), ImeSync::None);
    assert_eq!(h.text(), "jaź");
    e.set_selection(0, "jaź".len());
    h.edited(&e);
    assert_eq!(
        h.selection(),
        Selection {
            anchor: 0,
            focus: 4
        }
    );
    e.commit_text("Łódź");
    assert_eq!(h.edited(&e), ImeSync::None);
    assert_eq!(h.text(), "Łódź");
}

/// A single-line field turns a committed line break into a space: the editable is told (a
/// restart with the field's text).
#[test]
fn refused_text_restarts() {
    let mut h = H::new(polish(), 1000);
    h.turn();
    let mut e = h.editable();
    e.commit_text("ą\nę");
    match h.edited(&e) {
        ImeSync::Restart(m) => assert_eq!(m.text, "ą ę"),
        other => panic!("{other:?}"),
    }
    assert_eq!(h.text(), "ą ę");
    // A multi-line field keeps it.
    let mut h = H::new(
        TextInputOptions {
            multiline: true,
            purpose: InputPurpose::Multiline,
            ..TextInputOptions::default()
        },
        1000,
    );
    h.turn();
    let mut e = h.editable();
    e.commit_text("ą\nę");
    assert_eq!(h.edited(&e), ImeSync::None);
    assert_eq!(h.text(), "ą\nę");
}

/// The app's own changes: a key typed restarts (other text), a caret moved by the app updates
/// the selection only; a field leaving turns the editor off.
#[test]
fn app_changes_are_told() {
    let mut h = H::new(polish(), 1000);
    h.turn();
    h.tw.simulate_typing(&mut h.app, "żółw");
    match h.turn() {
        ImeSync::Restart(m) => {
            assert_eq!((m.text.as_str(), m.selection, m.base), ("żółw", (7, 7), 0))
        }
        other => panic!("{other:?}"),
    }
    h.tw.simulate_keystrokes(&mut h.app, "left");
    match h.turn() {
        ImeSync::Selection(m) => assert_eq!(m.selection, (6, 6)),
        other => panic!("{other:?}"),
    }
    assert_eq!(h.turn(), ImeSync::None, "nothing new");
    // The field left.
    h.app.update_window(h.tw.id, |w, _| w.blur());
    assert_eq!(h.turn(), ImeSync::Off);
    assert_eq!(h.turn(), ImeSync::None);
}

/// In a long text the editable holds a window around the caret; typing in it keeps the window
/// (no restart), a caret moved far away moves it (a restart with another base).
#[test]
fn window_around_the_caret() {
    let long = "Pchnąć w tę łódź jeża lub ośm skrzyń fig. ".repeat(60);
    let mut h = H::new(
        TextInputOptions {
            text: long.clone(),
            ..TextInputOptions::default()
        },
        64,
    );
    let middle = long.len() / 2;
    let middle = (0..=middle)
        .rev()
        .find(|&i| long.is_char_boundary(i))
        .unwrap();
    h.app.update_window(h.tw.id, |w, cx| {
        let hd = w.input_handler().unwrap();
        hd.borrow_mut()
            .set_selection(Selection::caret(middle), w, cx);
    });
    let first = match h.turn() {
        ImeSync::Restart(m) => m,
        other => panic!("{other:?}"),
    };
    assert!(first.base > 0 && first.base + first.text.len() < long.len());
    assert!(first.text.len() <= 64 * 2 + 4, "{}", first.text.len());
    assert_eq!(first.field_len, long.len());
    assert_eq!(&long[first.base..first.base + first.text.len()], first.text);
    let mut e = h.editable();
    for c in ["ż", "ó", "ł", "w"] {
        e.commit_text(c);
        assert_eq!(h.edited(&e), ImeSync::None, "typing {c} kept the window");
    }
    let t = h.text();
    assert_eq!(&t[middle..middle + "żółw".len()], "żółw");
    assert_eq!(h.told.as_ref().unwrap().base, first.base);
    // The caret to the text's end: a new window, the field's end its end.
    h.tw.simulate_keystrokes(&mut h.app, "ctrl-end");
    match h.turn() {
        ImeSync::Restart(m) => {
            assert_eq!(m.base + m.text.len(), t.len());
            assert_eq!(m.selection, (m.text.len(), m.text.len()));
        }
        other => panic!("{other:?}"),
    }
}

/// Offsets from Java beyond the text, inside a character, a reversed selection, an empty
/// composing region: clamped, never a panic.
#[test]
fn malformed_offsets_are_clamped() {
    let m = ImeMirror {
        base: 10,
        field_len: 20,
        text: "ąę".into(),
        selection: (0, 0),
        composing: None,
    };
    let e = m.edited("ąęś", (99, 1), Some((5, 5)));
    assert_eq!(e.selection, (6, 0));
    assert_eq!(e.composing, None);
    assert_eq!(e.field_len, 22);
    let e = m.edited("ąę", (3, 1), Some((4, 1)));
    assert_eq!(e.selection, (2, 0));
    assert_eq!(e.composing, Some((0, 4)));
    // Applied through a field: the reversed selection kept as anchor and focus.
    let mut h = H::new(polish(), 1000);
    h.tw.simulate_typing(&mut h.app, "źdźbło");
    h.turn();
    let mut e = h.editable();
    e.set_selection(5, 2);
    h.edited(&e);
    assert_eq!(
        h.selection(),
        Selection {
            anchor: 5,
            focus: 2
        }
    );
}

#[test]
fn editor_info_by_purpose() {
    use atrament_winit::androidime::editor::*;
    let (t, o) = editor_info(InputPurpose::Text);
    assert_eq!(t & 0xf, TYPE_CLASS_TEXT);
    assert_ne!(t & TYPE_TEXT_FLAG_AUTO_CORRECT, 0);
    assert_eq!(o & 0xff, IME_ACTION_DONE);
    let (t, o) = editor_info(InputPurpose::Multiline);
    assert_ne!(t & TYPE_TEXT_FLAG_MULTI_LINE, 0);
    assert_ne!(o & IME_FLAG_NO_ENTER_ACTION, 0);
    let (t, _) = editor_info(InputPurpose::Password);
    assert_eq!(t & 0xff0, TYPE_TEXT_VARIATION_PASSWORD);
    assert_eq!(
        t & TYPE_TEXT_FLAG_AUTO_CORRECT,
        0,
        "no suggestions for a password"
    );
    assert_eq!(editor_info(InputPurpose::Number).0 & 0xf, TYPE_CLASS_NUMBER);
    assert_eq!(
        editor_info(InputPurpose::Search).1 & 0xff,
        IME_ACTION_SEARCH
    );
    assert_eq!(editor_info(InputPurpose::Url).1 & 0xff, IME_ACTION_GO);
    assert_eq!(
        editor_info(InputPurpose::Email).0 & 0xff0,
        TYPE_TEXT_VARIATION_EMAIL_ADDRESS
    );
    for p in [InputPurpose::Text, InputPurpose::Url] {
        assert_ne!(editor_info(p).1 & IME_FLAG_NO_FULLSCREEN, 0);
    }
}
