//! tst_atrament_imeedit (`tests/atrament/freedesktop/tst_atrament_imeedit.cpp`), ported for the
//! Wayland host's text input (`imeedit`): a commit at the caret or over the selection, a preedit
//! marked, replaced and ended, the surrounding text deleted around the selection (autocorrect: "c"
//! becoming "ć"), what the input method is told back without the preedit and within its 4000
//! bytes, the content type of each purpose. Offsets are UTF-8 bytes.

use std::path::Path;

use atrament_base::{Size, TextRange};
use atrament_text::FontCollection;
use atrament_ui::platform::{InputPurpose, Selection};
use atrament_ui::testplatform::{TestPlatform, TestWindow};
use atrament_ui::textinput::{TextInput, TextInputOptions};
use atrament_ui::*;
use atrament_winit::imeedit::*;

struct Form {
    field: Entity<TextInput>,
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(10.0)
            .text_size(16.0)
            .child(self.field.clone())
    }
}

struct Field {
    _platform: std::rc::Rc<TestPlatform>,
    app: App,
    tw: TestWindow,
    form: Entity<Form>,
}

impl Field {
    fn new(text: &str) -> Field {
        Field::with(text, InputPurpose::Multiline)
    }
    fn with(text: &str, purpose: InputPurpose) -> Field {
        let platform = TestPlatform::new();
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts");
        let mut fonts = FontCollection::new();
        fonts.add_font_file(dir.join("ui/BrulionInter-Regular.ttf"));
        let mut app = App::new(platform.clone(), fonts);
        let form = app.new_entity(|cx| Form {
            field: cx.new_entity(|cx| {
                TextInput::new(
                    cx,
                    TextInputOptions {
                        multiline: true,
                        purpose,
                        ..TextInputOptions::default()
                    },
                )
            }),
        });
        let tw = platform.open_window(
            &mut app,
            Size {
                width: 400.0,
                height: 300.0,
            },
            1.0,
            form.view(),
        );
        let mut f = Field {
            _platform: platform,
            app,
            tw,
            form,
        };
        f.tw.simulate_click(&mut f.app, atrament_base::pt(20.0, 20.0));
        if !text.is_empty() {
            let t = text.to_string();
            f.with_handler(move |w, cx| {
                let h = w.input_handler().unwrap();
                h.borrow_mut().replace_text(None, &t, w, cx);
            });
        }
        f
    }
    fn with_handler<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let r = self.app.update_window(self.tw.id, f).unwrap();
        self.tw.settle(&mut self.app);
        r
    }
    fn apply(&mut self, e: ImeEvents) {
        assert!(self.with_handler(move |w, cx| apply_ime_events(w, cx, &e)));
    }
    fn text(&self) -> String {
        self.form
            .read(&self.app)
            .field
            .read(&self.app)
            .text()
            .to_string()
    }
    fn selection(&self) -> Selection {
        self.form.read(&self.app).field.read(&self.app).selection()
    }
    fn marked(&self) -> Option<TextRange> {
        self.form
            .read(&self.app)
            .field
            .read(&self.app)
            .marked_range()
    }
    fn select(&mut self, anchor: usize, focus: usize) {
        self.with_handler(move |w, cx| {
            let h = w.input_handler().unwrap();
            h.borrow_mut()
                .set_selection(Selection { anchor, focus }, w, cx);
        });
    }
    fn surrounding(&mut self, max: usize) -> Option<Surrounding> {
        self.with_handler(move |w, cx| surrounding_of(w, cx, max))
    }
}

fn commit(text: &str) -> ImeEvents {
    ImeEvents {
        commit: Some(text.into()),
        ..ImeEvents::default()
    }
}

fn preedit(text: &str, begin: i32, end: i32) -> ImeEvents {
    ImeEvents {
        preedit: Some(text.into()),
        preedit_cursor_begin: begin,
        preedit_cursor_end: end,
        ..ImeEvents::default()
    }
}

#[test]
fn commit_at_the_caret() {
    let mut f = Field::new("ab");
    f.select(1, 1);
    f.apply(commit("ż"));
    assert_eq!(f.text(), "ażb");
    assert_eq!(f.selection(), Selection::caret(3));
    assert_eq!(f.marked(), None);
}

#[test]
fn commit_over_the_selection() {
    let mut f = Field::new("zażółć");
    f.select(2, 8); // "żół"
    f.apply(commit("ę"));
    assert_eq!(f.text(), "zaęć");
    assert_eq!(f.selection(), Selection::caret(4));
}

#[test]
fn preedit_marked_then_committed() {
    let mut f = Field::new("za");
    f.apply(preedit("ż", 2, 2));
    assert_eq!(f.text(), "zaż");
    assert_eq!(f.marked(), Some(TextRange::new(2, 4)));
    assert_eq!(f.selection(), Selection::caret(4));
    // The next done commits it: the preedit gone, the text once.
    f.apply(commit("ż"));
    assert_eq!(f.text(), "zaż");
    assert_eq!(f.marked(), None);
    assert_eq!(f.selection(), Selection::caret(4));
}

#[test]
fn preedit_replaced_by_the_next() {
    let mut f = Field::new("x");
    f.apply(preedit("z", 1, 1));
    f.apply(preedit("żó", 2, 2)); // caret inside: after ż
    assert_eq!(f.text(), "xżó");
    assert_eq!(f.marked(), Some(TextRange::new(1, 5)));
    assert_eq!(f.selection(), Selection::caret(3));
    // An empty done ends it: the preedit removed, nothing committed.
    f.apply(ImeEvents::default());
    assert_eq!(f.text(), "x");
    assert_eq!(f.marked(), None);
}

#[test]
fn preedit_caret_hidden_or_inside_a_letter() {
    let mut f = Field::new("");
    f.apply(preedit("łą", -1, -1));
    assert_eq!(f.text(), "łą");
    assert_eq!(f.selection(), Selection::caret(4), "at its end");
    // A caret inside a letter (malformed): before it.
    let mut f = Field::new("");
    f.apply(preedit("łą", 1, 3));
    assert_eq!(f.selection().range(), TextRange::new(0, 2));
}

#[test]
fn autocorrect_deletes_before_the_caret() {
    let mut f = Field::new("zażółc");
    f.apply(ImeEvents {
        delete_before: 1, // the "c"
        ..commit("ć")
    });
    assert_eq!(f.text(), "zażółć");
    // Two-byte letters: 4 bytes are two of them.
    f.apply(ImeEvents {
        delete_before: 4,
        ..ImeEvents::default()
    });
    assert_eq!(f.text(), "zażó");
    assert_eq!(f.selection(), Selection::caret(6));
    // Inside a letter (3 bytes: one and a half): the whole letters within it.
    f.apply(ImeEvents {
        delete_before: 3,
        ..ImeEvents::default()
    });
    assert_eq!(f.text(), "zaż");
}

#[test]
fn delete_around_the_selection_keeps_it() {
    let mut f = Field::new("abcdef");
    f.select(2, 4); // "cd"
    f.apply(ImeEvents {
        delete_before: 1,
        delete_after: 1,
        ..ImeEvents::default()
    });
    assert_eq!(f.text(), "acdf");
    assert_eq!(f.selection().range(), TextRange::new(1, 3));
}

#[test]
fn delete_at_the_edges() {
    // More than there is: what there is; an emoji (4 bytes) whole.
    let mut f = Field::new("😀a");
    f.select(4, 4);
    f.apply(ImeEvents {
        delete_before: 100,
        delete_after: 100,
        ..ImeEvents::default()
    });
    assert_eq!(f.text(), "");
}

#[test]
fn surrounding_without_the_preedit() {
    let mut f = Field::new("zażółć gęślą");
    f.select(10, 10);
    f.apply(preedit("jaźń", 4, 4));
    let s = f.surrounding(4000).unwrap();
    assert_eq!(s.text, "zażółć gęślą");
    assert_eq!(
        (s.cursor, s.anchor),
        (10, 10),
        "after \"zażółć\": the preedit's place"
    );
}

#[test]
fn surrounding_within_its_bytes() {
    // 5000 "ą" (10000 bytes), the caret in the middle: 4000 bytes at most, whole letters.
    let mut f = Field::new(&"ą".repeat(5000));
    f.select(5000, 5000);
    let s = f.surrounding(4000).unwrap();
    assert!(
        s.text.len() <= 4000 && s.text.len() >= 3998,
        "{}",
        s.text.len()
    );
    assert_eq!(s.text.len() % 2, 0);
    assert_eq!(s.cursor, 2000);
    assert_eq!(s.text, "ą".repeat(s.text.len() / 2));
    // A small budget: still whole letters.
    let small = f.surrounding(5).unwrap();
    assert_eq!((small.text.len(), small.cursor), (4, 2));
}

#[test]
fn surrounding_of_a_selection() {
    let mut f = Field::new("ala ma kota");
    f.select(8, 4); // backwards: "ma k"
    let s = f.surrounding(4000).unwrap();
    assert_eq!(s.text, "ala ma kota");
    assert_eq!((s.anchor, s.cursor), (8, 4));
}

#[test]
fn content_types() {
    assert_eq!(content_type_of(InputPurpose::Text), (0x7, 0));
    assert_eq!(content_type_of(InputPurpose::Multiline), (0x207, 0));
    assert_eq!(content_type_of(InputPurpose::Url), (0x1, 5));
    assert_eq!(content_type_of(InputPurpose::Email), (0x1, 6));
    assert_eq!(content_type_of(InputPurpose::Number), (0, 3));
    assert_eq!(content_type_of(InputPurpose::Password), (0xc0, 8));
    assert_eq!(content_type_of(InputPurpose::Search), (0, 0));
}

/// What makes a done empty: none of its parts (an empty preedit or commit string still counts).
#[test]
fn empty_events() {
    assert!(ImeEvents::default().is_empty());
    assert!(!preedit("", 0, 0).is_empty());
    assert!(!commit("").is_empty());
    assert!(
        !ImeEvents {
            delete_before: 1,
            ..ImeEvents::default()
        }
        .is_empty()
    );
    assert!(
        !ImeEvents {
            delete_after: 1,
            ..ImeEvents::default()
        }
        .is_empty()
    );
}

#[test]
fn no_field_no_edit() {
    let mut f = Field::new("ą");
    f.with_handler(|w, _| w.blur());
    assert!(!f.with_handler(|w, cx| apply_ime_events(w, cx, &commit("x"))));
    assert_eq!(f.with_handler(|w, cx| surrounding_of(w, cx, 10)), None);
}
