//! tst_atrament_web's pure cases (`tests/atrament/web/tst_atrament_web.cpp`), ported for the web
//! host's `webinput`: DOM keys as keystrokes (named keys, letters and their text, modifiers alone,
//! AltGr, Ctrl on another layout), and the hidden textarea's mirror of the focused field — the
//! text around the caret, its edits as the field's ranges, a composition marked then committed or
//! cancelled, Android's input events. Offsets are UTF-8 bytes.

use std::path::Path;

use atrament_base::{Size, TextRange};
use atrament_text::FontCollection;
use atrament_ui::platform::Selection;
use atrament_ui::testplatform::{TestPlatform, TestWindow};
use atrament_ui::textinput::{TextInput, TextInputOptions};
use atrament_ui::*;
use atrament_winit::webinput::*;

fn key(dom: &str, code: &str, mask: u32) -> Keystroke {
    keystroke_from_dom(dom, code, modifiers_from_mask(mask)).unwrap_or_default()
}

#[test]
fn named_keys() {
    for (dom, name) in [
        ("Enter", "enter"),
        ("Escape", "escape"),
        ("Tab", "tab"),
        ("Backspace", "backspace"),
        ("Delete", "delete"),
        ("Home", "home"),
        ("End", "end"),
        ("PageUp", "pageup"),
        ("PageDown", "pagedown"),
        ("ArrowLeft", "left"),
        ("ArrowRight", "right"),
        ("ArrowUp", "up"),
        ("ArrowDown", "down"),
        ("F1", "f1"),
        ("F12", "f12"),
        ("F24", "f24"),
        ("ContextMenu", "menu"),
    ] {
        let k = key(dom, "", 0);
        assert_eq!(k.key, name, "{dom}");
        assert!(k.key_char.is_empty(), "{dom} types nothing");
    }
    // The space: named, and it types itself.
    let space = key(" ", "Space", 0);
    assert_eq!(
        (space.key.as_str(), space.key_char.as_str()),
        ("space", " ")
    );
}

#[test]
fn letters_and_their_text() {
    let a = key("a", "KeyA", 0);
    assert_eq!((a.key.as_str(), a.key_char.as_str()), ("a", "a"));
    let upper = key("Ż", "KeyZ", MOD_SHIFT);
    assert_eq!((upper.key.as_str(), upper.key_char.as_str()), ("ż", "Ż"));
    assert!(upper.modifiers.shift);
    for (u, l) in [
        ("Я", "я"),
        ("Ё", "ё"),
        ("Ω", "ω"),
        ("Ą", "ą"),
        ("Ń", "ń"),
        ("Ā", "ā"),
        ("Ĺ", "ĺ"),
        ("Ň", "ň"),
        ("Ŋ", "ŋ"),
        ("Ź", "ź"),
        ("Ž", "ž"),
        ("Ѐ", "ѐ"),
        ("Џ", "џ"),
        ("Α", "α"),
        ("À", "à"),
        ("Þ", "þ"),
    ] {
        assert_eq!(key(u, "", MOD_SHIFT).key, l, "{u}");
    }
    for same in ["ą", "ł", "ż", "ň", "ž", "ſ", "ĸ", "ß", "×", "€", "z"] {
        assert_eq!(key(same, "", 0).key, same);
    }
    assert_eq!(key("?", "Slash", MOD_SHIFT).key_char, "?");
    assert_eq!(key("-", "Minus", 0).key, "-");
    // An emoji (two UTF-16 units) is one key.
    assert_eq!(key("😀", "", 0).key_char, "😀");
    // Ctrl and Super type nothing.
    assert_eq!(key("s", "KeyS", MOD_CTRL).key_char, "");
    assert_eq!(key("s", "KeyS", MOD_META).key_char, "");
    assert!(key("s", "KeyS", MOD_META).modifiers.platform);
    assert_eq!(key("s", "KeyS", MOD_CTRL).to_string(), "ctrl-s");
    // Alt alone still names the key.
    assert_eq!(key("x", "KeyX", MOD_ALT).to_string(), "alt-x");
}

#[test]
fn modifier_only_keys_are_none() {
    for k in [
        "Shift",
        "Control",
        "Alt",
        "Meta",
        "AltGraph",
        "CapsLock",
        "Dead",
        "Process",
        "Unidentified",
        "",
        "F123",
        "Fn",
    ] {
        assert!(
            keystroke_from_dom(k, "", Modifiers::default()).is_none(),
            "{k}"
        );
    }
}

#[test]
fn alt_graph_types_its_letter() {
    // The Polish layout: AltGr+a is ą. Windows browsers report AltGr as Ctrl+Alt with AltGraph on:
    // that is a letter, no shortcut.
    let k = key("ą", "KeyA", MOD_CTRL | MOD_ALT | MOD_ALT_GRAPH);
    assert_eq!((k.key.as_str(), k.key_char.as_str()), ("ą", "ą"));
    assert!(!k.modifiers.control && !k.modifiers.alt);
    let upper = key("Ę", "KeyE", MOD_ALT_GRAPH | MOD_SHIFT);
    assert_eq!((upper.key.as_str(), upper.key_char.as_str()), ("ę", "Ę"));
}

#[test]
fn control_on_another_layout_uses_the_key_position() {
    // Ctrl+C on a Russian layout gives key "с": the shortcut is still ctrl-c.
    assert_eq!(key("с", "KeyC", MOD_CTRL).to_string(), "ctrl-c");
    assert_eq!(key("ą", "KeyA", MOD_CTRL).to_string(), "ctrl-a");
    assert_eq!(key("1", "Digit1", MOD_CTRL).to_string(), "ctrl-1");
    // A layout whose letters are other ASCII letters keeps its letters (German: z at KeyY).
    assert_eq!(key("z", "KeyY", MOD_CTRL).to_string(), "ctrl-z");
    assert_eq!(key("y", "KeyZ", MOD_CTRL).to_string(), "ctrl-y");
    // AZERTY's digit row types symbols: Ctrl on it is still the digit.
    assert_eq!(key("&", "Digit1", MOD_CTRL).to_string(), "ctrl-1");
}

#[test]
fn appearance_and_utf16_offsets() {
    let a = appearance_from_mask(APPEARANCE_DARK | APPEARANCE_HIGH_CONTRAST);
    assert!(a.dark && a.high_contrast && !a.reduced_motion);
    assert_eq!(a.text_scale, 1.0);
    let t = "Zażółć 😀";
    assert_eq!(utf16_to_byte(t, 3), 4); // after "Zaż"
    assert_eq!(utf16_to_byte(t, 7), 11); // the emoji's start
    assert_eq!(utf16_to_byte(t, 8), 15); // (inside it: after it)
    assert_eq!(utf16_to_byte(t, 100), t.len());
    assert_eq!(byte_to_utf16(t, 4), 3);
    assert_eq!(byte_to_utf16(t, t.len()), 9);
}

// --- the textarea's mirror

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

struct H {
    platform: std::rc::Rc<TestPlatform>,
    app: App,
    tw: TestWindow,
    form: Entity<Form>,
}

fn fonts() -> FontCollection {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts");
    let mut f = FontCollection::new();
    f.add_font_file(dir.join("ui/BrulionInter-Regular.ttf"));
    f
}

impl H {
    fn new(focused: bool) -> H {
        let platform = TestPlatform::new();
        let mut app = App::new(platform.clone(), fonts());
        let form = app.new_entity(|cx| Form {
            field: cx.new_entity(|cx| TextInput::new(cx, TextInputOptions::default())),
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
        let h = H {
            platform,
            app,
            tw,
            form,
        };
        if focused {
            let mut h = h;
            h.tw.simulate_click(&mut h.app, atrament_base::pt(20.0, 20.0));
            let focused = h
                .app
                .window(h.tw.id)
                .is_some_and(|w| w.input_handler().is_some());
            assert!(focused, "the field focused");
            return h;
        }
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
    fn with<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let r = self.app.update_window(self.tw.id, f).expect("the window");
        self.tw.settle(&mut self.app);
        let _ = &self.platform;
        r
    }
    fn mirror(&mut self, radius: usize) -> Option<TextMirror> {
        self.with(|w, cx| mirror(w, cx, radius))
    }
    fn edited(
        &mut self,
        before: &TextMirror,
        after: &str,
        start: usize,
        end: usize,
        composition: Option<&str>,
    ) -> MirrorEdit {
        let before = before.clone();
        let after = after.to_string();
        let composition = composition.map(str::to_string);
        self.with(move |w, cx| {
            mirror_edited(w, cx, &before, &after, start, end, composition.as_deref())
        })
    }
    fn commit(&mut self, text: &str) -> bool {
        let text = text.to_string();
        self.with(move |w, cx| commit(w, cx, &text))
    }
    fn select(&mut self, anchor: usize, focus: usize) {
        self.with(|w, cx| {
            let h = w.input_handler().unwrap();
            h.borrow_mut()
                .set_selection(Selection { anchor, focus }, w, cx);
        });
    }
}

/// The hidden textarea mirrors the field around its caret (what Gboard reads for autocorrect and
/// suggestions).
#[test]
fn mirror_is_the_text_around_the_caret() {
    let mut h = H::new(true);
    h.commit("Zażółć gęślą jaźń");
    // The caret after "Zażółć" (6 characters, 10 bytes).
    h.select(10, 10);
    let m = h.mirror(4).unwrap();
    // Up to 4 characters on each side, the caret inside (the field's start not in it: no
    // sentinel).
    assert_eq!(m.text, "żółć gęś");
    assert_eq!(m.base, Some(2));
    assert_eq!((m.anchor, m.focus), (8, 8));
    h.select(0, 0);
    let m = h.mirror(4).unwrap();
    assert_eq!(m.text, " Zażó");
    assert_eq!(m.base, None); // a sentinel space before the field's start
    assert_eq!(m.focus, 1);
    // A selection mirrors as one: "gęślą" (bytes 11..19 of the field).
    h.select(11, 19);
    let m = h.mirror(100).unwrap();
    assert_eq!(m.text, " Zażółć gęślą jaźń");
    assert_eq!((m.anchor, m.focus), (12, 20));
    // No field: nothing.
    let mut none = H::new(false);
    assert_eq!(none.mirror(4), None);
}

#[test]
fn mirror_edits_replace_their_range() {
    let mut h = H::new(true);
    h.commit("Ala ma kot ");
    let m = h.mirror(100).unwrap();
    // An autocorrect: "kot" → "kota" (Gboard's insertReplacementText), the caret after the space.
    assert_eq!(
        h.edited(&m, " Ala ma kota ", 13, 13, None),
        MirrorEdit::Applied
    );
    assert_eq!(h.text(), "Ala ma kota ");
    assert_eq!(h.selection().focus, 12);
    // A word deleted backwards: "kota " → "".
    let m = h.mirror(100).unwrap();
    h.edited(&m, " Ala ma ", 8, 8, None);
    assert_eq!(h.text(), "Ala ma ");
    // The same letter again ("ma" → "maa"): one letter inserted after the others.
    h.commit("ma");
    let m = h.mirror(100).unwrap();
    let n = m.text.len() + 1;
    h.edited(&m, &format!("{}a", m.text), n, n, None);
    assert_eq!(h.text(), "Ala ma maa");
    // The first letter deleted: the caret at the field's very start.
    h.select(1, 1);
    let m = h.mirror(100).unwrap();
    h.edited(&m, " la ma maa", 1, 1, None);
    assert_eq!(h.text(), "la ma maa");
    assert_eq!(h.selection(), Selection::caret(0));
    // A mirror from the field's middle (no sentinel): its first letter is the field's.
    h.select(3, 3);
    let m = h.mirror(2).unwrap();
    assert_eq!(m.base, Some(1));
    assert_eq!(m.text, "a ma");
    h.edited(&m, "A ma", 1, 1, None);
    assert_eq!(h.text(), "lA ma maa");
    // Nothing changed: nothing happens.
    let m = h.mirror(100).unwrap();
    let t = m.text.clone();
    assert_eq!(h.edited(&m, &t, m.focus, m.focus, None), MirrorEdit::None);
    assert_eq!(h.text(), "lA ma maa");
}

#[test]
fn mirror_sentinel_is_backspace() {
    let mut h = H::new(true);
    h.commit("Ala");
    h.select(0, 0);
    let m = h.mirror(100).unwrap();
    // The sentinel deleted (a Backspace at the field's start): the host sends backspace.
    assert_eq!(h.edited(&m, "Ala", 0, 0, None), MirrorEdit::Backspace);
    assert_eq!(h.text(), "Ala");
}

#[test]
fn composition_marks_then_commits() {
    let mut h = H::new(true);
    h.commit("Ala ");
    // compositionupdate's text, the textarea holding it at the caret: marked in the field.
    let m = h.mirror(100).unwrap();
    h.edited(&m, " Ala z", 6, 6, Some("z"));
    let before = TextMirror {
        base: None,
        text: " Ala z".into(),
        anchor: 6,
        focus: 6,
    };
    h.edited(&before, " Ala ża", 8, 8, Some("ża"));
    assert_eq!(h.text(), "Ala ża");
    assert_eq!(h.marked(), Some(TextRange::new(4, 7)));
    // compositionend: committed where it was.
    h.commit("żaba");
    assert_eq!(h.text(), "Ala żaba");
    assert_eq!(h.marked(), None);
    assert_eq!(h.selection().focus, 9);
}

#[test]
fn composition_cancelled_leaves_nothing() {
    let mut h = H::new(true);
    let m = h.mirror(100).unwrap();
    h.edited(&m, " gęś", 6, 6, Some("gęś"));
    assert_eq!(h.marked(), Some(TextRange::new(0, 5)));
    h.commit("");
    assert_eq!(h.text(), "");
    assert_eq!(h.marked(), None);
    // With no field focused, nothing breaks and nothing is typed.
    let mut none = H::new(false);
    let empty = TextMirror::default();
    assert_eq!(none.edited(&empty, "x", 1, 1, Some("x")), MirrorEdit::None);
    assert_eq!(none.edited(&empty, "x", 1, 1, None), MirrorEdit::None);
    assert!(!none.commit("x"));
    assert_eq!(none.text(), "");
}

#[test]
fn android_text_and_backspace() {
    let mut h = H::new(true);
    // Gboard in Chrome: keydown 229, then `input` events the mirror turns into the field's edits.
    let m = h.mirror(100).unwrap();
    h.edited(&m, " Zażółć", 11, 11, None);
    assert_eq!(h.text(), "Zażółć");
    let m = h.mirror(100).unwrap();
    h.edited(&m, " Zażół", 9, 9, None); // deleteContentBackward
    assert_eq!(h.text(), "Zażół");
}

// --- the file input and the browser's decoder (tst_atrament_web's fileInputFromAPickRequest,
// decodedSizeAndPremultiplied)

#[test]
fn file_input_from_a_pick_request() {
    use atrament_ui::platform::{FilePickKind, FilePickRequest};
    let mut r = FilePickRequest {
        mime_types: vec!["image/*".into(), "application/pdf".into()],
        ..FilePickRequest::default()
    };
    let one = file_input_options(&r).expect("a file input");
    assert_eq!(one.accept, "image/*,application/pdf");
    assert!(!one.multiple && !one.directory);
    r.kind = FilePickKind::OpenFiles;
    r.mime_types.clear();
    let many = file_input_options(&r).unwrap();
    assert!(many.multiple && many.accept.is_empty());
    r.kind = FilePickKind::OpenFolder;
    let folder = file_input_options(&r).unwrap();
    assert!(folder.directory && folder.multiple);
    // Saving has no file input (the browser saves by downloading): no picker.
    r.kind = FilePickKind::SaveFile;
    assert_eq!(file_input_options(&r), None);
}

#[test]
fn picked_file_urls_carry_the_name() {
    let u = picked_file_url("blob:http://127.0.0.1:8080/1b2c", "Zdjęcia/żółw 1#.png");
    assert_eq!(
        u,
        "blob:http://127.0.0.1:8080/1b2c#Zdj%C4%99cia/%C5%BC%C3%B3%C5%82w%201%23.png"
    );
    assert_eq!(picked_file_url("blob:x", ""), "blob:x#");
}

#[test]
fn decoded_size_and_premultiplied() {
    assert_eq!(fit_within(4000, 3000, 1000), (1000, 750));
    assert_eq!(fit_within(3000, 4000, 1000), (750, 1000));
    assert_eq!(fit_within(800, 600, 1000), (800, 600));
    assert_eq!(fit_within(800, 600, 0), (800, 600));
    assert_eq!(fit_within(5000, 1, 100), (100, 1), "a sliver keeps a pixel");
    assert_eq!(fit_within(0, 0, 100), (0, 0));
    let mut px = vec![255, 128, 0, 255, 200, 100, 50, 128, 10, 20, 30, 0, 7];
    premultiply(&mut px);
    assert_eq!(px, vec![255, 128, 0, 255, 100, 50, 25, 128, 0, 0, 0, 0, 7]);
}

// --- files dropped from another app (winit's file drops: drops.rs)

#[test]
fn dropped_files_as_uris() {
    use atrament_winit::drops::*;
    assert_eq!(
        file_uri("/home/ola/Zdjęcia/żółw 1#.png"),
        "file:///home/ola/Zdj%C4%99cia/%C5%BC%C3%B3%C5%82w%201%23.png"
    );
    let d = file_data(&["/tmp/a.md".into(), "/tmp/ą b.txt".into()]);
    assert_eq!(d.files, ["/tmp/a.md", "/tmp/ą b.txt"]);
    assert_eq!(
        d.texts,
        [(
            "text/uri-list".to_string(),
            "file:///tmp/a.md\r\nfile:///tmp/%C4%85%20b.txt\r\n".to_string()
        )]
    );
    let o = file_offer();
    assert_eq!(o.mime_types, ["text/uri-list"]);
    assert_eq!(
        o.allowed,
        atrament_ui::platform::drop_actions(&[atrament_ui::platform::DropAction::Copy])
    );
}
