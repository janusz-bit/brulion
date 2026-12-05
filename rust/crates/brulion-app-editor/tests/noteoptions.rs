//! The note's own options in the block editor (`tests/app/editor/tst_editor_noteoptions.cpp`,
//! docs/UI.md "Note options"): the controller's `note_options` and its typed getters following the
//! text (also source mode), `set_note_option` writing the interface's key or the note's own, one
//! undo step each, "As in Settings" removing every spelling, the rest of the file byte for byte,
//! refusals.

mod common;

use brulion_app_editor::controller::ControllerEvent;
use brulion_app_editor::controller::properties::NoteOptionsView;
use common::PageFixture as Fixture;

const PAGE: &str = "Notatki/Kod.md";

fn fixture(content: &str) -> Fixture {
    fixture_in(content, "pl")
}

fn fixture_in(content: &str, locale: &str) -> Fixture {
    Fixture::with(PAGE, content, "2026-10-28 10:00", |_, page| {
        page.set_locale(locale)
    })
}

fn options(f: &Fixture) -> NoteOptionsView {
    f.page.note_options().clone()
}

fn set(f: &mut Fixture, name: &str, value: &str) -> bool {
    f.page.set_note_option(name, value).ok
}

fn option_changes(f: &mut Fixture) -> usize {
    f.count_events(|e| *e == ControllerEvent::NoteOptionsChanged)
}

#[test]
fn reads_the_options() {
    let f = fixture(
        "---\nnumery-linii: true\nramki: nie\nszerokosc-tekstu: szeroka\nzadania: ignoruj\n---\n- Zażółć gęślą jaźń\n",
    );
    assert_eq!(options(&f).line_numbers, "on");
    assert_eq!(options(&f).picture_frames, "off");
    assert_eq!(options(&f).text_width, "wide");
    assert_eq!(options(&f).tasks, "ignore");
    assert_eq!(f.page.code_line_numbers(), 1);
    assert_eq!(f.page.picture_frames(), 0);
    assert_eq!(f.page.text_width(), 960);
}

#[test]
fn no_options() {
    let f = fixture("# Notatka\n\nTekst\n");
    assert_eq!(options(&f).line_numbers, "");
    assert_eq!(options(&f).text_width, "");
    assert_eq!(options(&f).tasks, "");
    assert_eq!(f.page.code_line_numbers(), -1);
    assert_eq!(f.page.picture_frames(), -1);
    assert_eq!(f.page.text_width(), -1);
}

#[test]
fn set_writes_the_interfaces_key() {
    let before = "---\ntags: [kod]\n---\n- Zażółć gęślą jaźń\r\n";
    let mut f = fixture(before);
    assert!(set(&mut f, "lineNumbers", "on"));
    assert_eq!(
        f.text(),
        "---\ntags: [kod]\nnumery-linii: true\n---\n- Zażółć gęślą jaźń\r\n"
    );
    assert_eq!(f.page.code_line_numbers(), 1);
    assert_eq!(option_changes(&mut f), 1);
    assert!(set(&mut f, "textWidth", "full"));
    assert!(f.text().contains("\nszerokosc-tekstu: pełna\n"));
    assert_eq!(f.page.text_width(), 0);
    assert!(set(&mut f, "tasks", "ignore"));
    assert!(f.text().contains("\nzadania: ignoruj\n"));
    assert_eq!(options(&f).tasks, "ignore");
    // Changed in place: one line.
    assert!(set(&mut f, "lineNumbers", "off"));
    assert!(f.text().contains("\nnumery-linii: false\n"));
    assert_eq!(f.page.code_line_numbers(), 0);
    // "As in Settings" removes them: the text as it was.
    assert!(set(&mut f, "lineNumbers", ""));
    assert!(set(&mut f, "textWidth", ""));
    assert!(set(&mut f, "tasks", ""));
    assert_eq!(f.text(), before);
    assert_eq!(f.page.code_line_numbers(), -1);
    // Each edit was one undo step.
    f.page.undo();
    assert!(f.text().contains("\nzadania: ignoruj\n"));
    f.page.undo();
    f.page.undo();
    assert_eq!(f.page.code_line_numbers(), 0);
    f.page.undo();
    assert_eq!(f.page.code_line_numbers(), 1);
}

/// The light backing under pictures: on / off written as the interface's key, "As in Settings"
/// removes it; each change one undo step.
#[test]
fn picture_backing() {
    let mut f = fixture("---\ntags: [stos]\n---\n![[stos.png]]\n");
    assert_eq!(f.page.picture_backing(), -1);
    option_changes(&mut f);
    assert!(set(&mut f, "pictureBacking", "off"));
    assert_eq!(
        f.text(),
        "---\ntags: [stos]\njasne-tlo: false\n---\n![[stos.png]]\n"
    );
    assert_eq!(options(&f).picture_backing, "off");
    assert_eq!(f.page.picture_backing(), 0);
    assert!(set(&mut f, "pictureBacking", "on"));
    assert_eq!(
        f.text(),
        "---\ntags: [stos]\njasne-tlo: true\n---\n![[stos.png]]\n"
    );
    assert_eq!(f.page.picture_backing(), 1);
    assert_eq!(option_changes(&mut f), 2);
    assert!(set(&mut f, "pictureBacking", ""));
    assert_eq!(f.text(), "---\ntags: [stos]\n---\n![[stos.png]]\n");
    assert_eq!(f.page.picture_backing(), -1);
    f.page.undo();
    assert_eq!(f.page.picture_backing(), 1);
    f.page.undo();
    assert_eq!(f.page.picture_backing(), 0);
    let mut g = fixture_in("Tekst\n", "en");
    assert!(set(&mut g, "pictureBacking", "off"));
    assert_eq!(g.text(), "---\npicture-backing: false\n---\nTekst\n");
    assert!(!set(&mut g, "pictureBacking", "tak"));
}

#[test]
fn english_interface() {
    let mut f = fixture_in("Tekst\n", "en");
    assert!(set(&mut f, "pictureFrames", "on"));
    assert!(set(&mut f, "textWidth", "narrow"));
    assert!(set(&mut f, "tasks", "ignore"));
    assert_eq!(
        f.text(),
        "---\npicture-frames: true\ntext-width: narrow\ntasks: ignore\n---\nTekst\n"
    );
    assert_eq!(f.page.picture_frames(), 1);
    assert_eq!(f.page.text_width(), 600);
}

/// The note's key keeps its place, its spelling and its language, whatever the interface's.
#[test]
fn the_notes_key_stays() {
    let mut f = fixture_in(
        "---\nSzerokosc-Tekstu: wąska\nZadania: nie\n---\nTekst\n",
        "en",
    );
    assert_eq!(f.page.text_width(), 600);
    assert!(set(&mut f, "textWidth", "wide"));
    assert!(set(&mut f, "tasks", "ignore"));
    assert_eq!(
        f.text(),
        "---\nSzerokosc-Tekstu: szeroka\nZadania: ignoruj\n---\nTekst\n"
    );
    let mut g = fixture("---\nText-Width: full\n---\nTekst\n");
    assert!(set(&mut g, "textWidth", "normal"));
    assert_eq!(g.text(), "---\nText-Width: normal\n---\nTekst\n");
}

/// "As in Settings" takes out every spelling of the option, in both blocks.
#[test]
fn removing_takes_every_spelling() {
    let mut f = fixture("---\nline-numbers: true\nnumery-linii: false\na: 1\n---\nTekst\n");
    assert_eq!(f.page.code_line_numbers(), 1);
    assert!(set(&mut f, "lineNumbers", ""));
    assert_eq!(f.text(), "---\na: 1\n---\nTekst\n");
    let mut g = fixture("tasks:: ignore\nzadania:: ignoruj\nalias:: Kod\n\n- blok\n");
    assert!(set(&mut g, "tasks", ""));
    assert_eq!(g.text(), "alias:: Kod\n\n- blok\n");
    // Nothing to remove: unchanged, still ok.
    let r = g.page.set_note_option("lineNumbers", "");
    assert!(r.ok);
    assert_eq!(r.status, "unchanged");
}

#[test]
fn note_language() {
    // The note's language (docs/UI.md "Spell checking").
    for (name, content, language) in [
        ("lang", "---\nlang: es\n---\nel perro\n", "es"),
        ("region", "---\nlang: es-ES\n---\nel perro\n", "es"),
        (
            "language, capitals",
            "---\nlanguage: DE_at\n---\nder Hund\n",
            "de",
        ),
        ("logseq", "lang:: pl\n\n- zażółć gęślą jaźń\n", "pl"),
        ("none", "# Notatka\n\nTekst\n", ""),
        ("empty", "---\nlang:\n---\nTekst\n", ""),
        // Beyond the C++ rows: `lang` wins when written, even when its primary part is empty.
        (
            "lang before language",
            "---\nlang: -x\nlanguage: de\n---\nTekst\n",
            "",
        ),
        (
            "empty lang, language",
            "---\nlang:\nlanguage: de\n---\nTekst\n",
            "de",
        ),
    ] {
        let f = fixture(content);
        assert_eq!(f.page.note_language(), language, "{name}");
    }
}

#[test]
fn note_language_follows_the_text() {
    let mut f = fixture("---\nlang: es\n---\nel perro\n");
    f.page.set_source_mode(true);
    f.page.set_source_text("---\nlang: en\n---\nthe dog\n");
    f.page.set_source_mode(false);
    assert_eq!(f.page.note_language(), "en");
    assert!(f.count_events(|e| *e == ControllerEvent::PagePropertiesChanged) > 0);
}

#[test]
fn logseq_page() {
    let mut f = fixture("alias:: Kod\n\n- blok\n");
    assert!(set(&mut f, "lineNumbers", "on"));
    assert_eq!(f.text(), "alias:: Kod\nnumery-linii:: true\n\n- blok\n");
    assert_eq!(f.page.code_line_numbers(), 1);
}

#[test]
fn source_mode_follows() {
    let mut f = fixture("Tekst\n");
    f.page.set_source_mode(true);
    assert!(set(&mut f, "pictureFrames", "off"));
    assert_eq!(f.page.source_text(), "---\nramki: false\n---\nTekst\n");
    assert_eq!(f.page.picture_frames(), 0);
    // Typed in the source: the options follow when the source is left.
    f.page.set_source_text("---\nramki: tak\n---\nTekst\n");
    f.page.set_source_mode(false);
    assert_eq!(f.page.picture_frames(), 1);
}

#[test]
fn refusals() {
    let text = "---\na: 1\n---\nTekst\n";
    let mut f = fixture(text);
    for (name, value) in [
        ("lineNumbers", "tak"),
        ("textWidth", "wąska"),
        ("textWidth", "960"),
        ("tasks", "on"),
        ("line-numbers", "on"),
        ("", ""),
    ] {
        let r = f.page.set_note_option(name, value);
        assert!(!r.ok, "{name} {value}");
        assert_eq!(r.status, "invalidValue");
        assert!(!r.reason.is_empty());
    }
    assert_eq!(f.text(), text);
    // A frontmatter that cannot be edited safely is left alone.
    let mut bad = fixture("---\n- lista\n---\nTekst\n");
    assert!(!set(&mut bad, "lineNumbers", "on"));
    assert_eq!(bad.text(), "---\n- lista\n---\nTekst\n");
    // Reading mode: nothing is written.
    let mut reading = fixture(text);
    reading.page.set_read_only(true);
    assert!(!set(&mut reading, "lineNumbers", "on"));
    assert_eq!(reading.text(), text);
    let r = reading.page.set_note_option("lineNumbers", "on");
    assert_eq!((r.status, r.reason.as_str()), ("", "readingMode"));
}
