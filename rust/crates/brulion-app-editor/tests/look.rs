//! The page's look in the block editor (`tests/app/editor/tst_editor_look.cpp`, docs/UI.md "Page
//! icon and cover"): the controller's `look` following the text (also source mode), the icon and
//! cover edits (one undo step each, only their lines change, refusals), a cover's file and a cover
//! from the internet (nothing fetched before it is allowed).
//!
//! `showWebPicture` is the host's `load_web_picture`, which is all it calls for a web URL.

mod common;

use brulion_app_editor::controller::ControllerEvent;
use brulion_app_editor::controller::properties::CoverView;
use brulion_app_editor::host::{EditorHost, HostEvent};
use common::PageFixture as Fixture;

const PAGE: &str = "Notatki/Wycieczka.md";

fn fixture(content: &str) -> Fixture {
    Fixture::new(PAGE, content, "2026-10-28 10:00")
}

fn icon(f: &Fixture) -> (&'static str, String) {
    let look = f.page.look();
    (look.icon_kind, look.icon_name.clone())
}

fn cover(f: &Fixture) -> CoverView {
    f.page.look().cover.clone()
}

/// A tiny valid PNG (1×1).
fn png() -> Vec<u8> {
    brulion_qt::base64::decode_strict(
        b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
    )
    .unwrap()
}

#[test]
fn reads_the_look() {
    let f = fixture(
        "---\nicon: 🚀\nbanner: \"![[góry.png]]\"\nbanner_y: 0.2\n---\n- Zażółć gęślą jaźń\n",
    );
    assert_eq!(icon(&f), ("emoji", "🚀".to_owned()));
    assert_eq!(cover(&f).kind, "file");
    assert_eq!(cover(&f).target, "góry.png");
    assert_eq!(cover(&f).position, 0.2);
    // No such file in the notebook (yet).
    assert_eq!(cover(&f).state, "missing");
}

#[test]
fn cover_file_follows_the_notebook() {
    let mut f = fixture("---\nbanner: \"![[góry.png]]\"\n---\nTekst\n");
    assert_eq!(cover(&f).state, "missing");
    let path = f.host.save_attachment("góry.png", &png());
    assert!(!path.is_empty());
    f.page.handle_host_event(&HostEvent::IndexChanged);
    f.pump();
    assert_eq!(cover(&f).state, "ready");
    assert!(f.count_events(|e| *e == ControllerEvent::LookChanged) > 0);
    assert!(!cover(&f).url.is_empty());
}

#[test]
fn set_and_remove_the_icon() {
    let before = "---\ntags: [dom]\n---\n- Zażółć gęślą jaźń\r\n";
    let mut f = fixture(before);
    let r = f.page.set_page_icon("emoji", "🌳");
    assert!(r.ok);
    assert_eq!(
        f.text(),
        "---\ntags: [dom]\nicon: 🌳\n---\n- Zażółć gęślą jaźń\r\n"
    );
    assert_eq!(icon(&f).1, "🌳");
    // An app icon is written as Iconize writes it.
    let r = f.page.set_page_icon("app", "book-open");
    assert!(r.ok);
    assert_eq!(
        f.text(),
        "---\ntags: [dom]\nicon: LiBookOpen\n---\n- Zażółć gęślą jaźń\r\n"
    );
    // Removed: the text as it was; each edit was one undo step.
    let r = f.page.set_page_icon("", "");
    assert!(r.ok);
    assert_eq!(f.text(), before);
    f.page.undo();
    assert_eq!(
        f.text(),
        "---\ntags: [dom]\nicon: LiBookOpen\n---\n- Zażółć gęślą jaźń\r\n"
    );
    f.page.undo();
    assert_eq!(icon(&f).1, "🌳");
    f.page.undo();
    assert_eq!(f.text(), before);
}

#[test]
fn removing_takes_banners_icon_too() {
    let mut f = fixture("---\nicon: FasHome\nbanner_icon: 🌳\na: 1\n---\nTekst\n");
    assert_eq!(icon(&f).1, "🌳");
    assert!(f.page.set_page_icon("", "").ok);
    assert_eq!(f.text(), "---\na: 1\n---\nTekst\n");
    assert_eq!(icon(&f).0, "");
}

#[test]
fn refusals() {
    let text = "---\na: 1\n---\nTekst\n";
    let mut f = fixture(text);
    let r = f.page.set_page_icon("emoji", "dom");
    assert!(!r.ok);
    assert_eq!(r.status, "invalidValue");
    assert!(!r.reason.is_empty());
    assert!(!f.page.set_page_icon("app", "Zła nazwa").ok);
    let r = f.page.set_page_cover("assets/a]]b.png");
    assert!(!r.ok);
    assert_eq!(r.reason, "This file's name cannot be used in a link");
    assert_eq!(f.text(), text);
    // A frontmatter that cannot be edited safely is left alone.
    let mut bad = fixture("---\n- lista\n---\nTekst\n");
    assert!(!bad.page.set_page_icon("emoji", "🚀").ok);
    assert_eq!(bad.text(), "---\n- lista\n---\nTekst\n");
    // Reading mode: refused (tst_editor_readonly's rows of these edits).
    let mut reading = fixture(text);
    reading.page.set_read_only(true);
    reading.page.take_events();
    assert!(!reading.page.set_page_icon("emoji", "📚").ok);
    assert!(!reading.page.set_page_cover("assets/okładka.png").ok);
    assert!(!reading.page.set_page_cover_position(0.5).ok);
    assert!(
        !reading
            .page
            .set_page_property("", "status", &"w toku".into(), "text")
            .ok
    );
    assert!(!reading.page.add_page_list_item("tags", "dom").ok);
    assert!(!reading.page.apply_content_edit(|_| "inny\n".into()));
    assert_eq!(
        reading.count_events(|e| *e == ControllerEvent::EditRefused),
        6
    );
    assert_eq!(reading.text(), text);
}

#[test]
fn logseq_page() {
    let mut f = fixture("tags:: dom\n\n- blok\n");
    assert!(f.page.set_page_icon("emoji", "📚").ok);
    assert_eq!(f.text(), "tags:: dom\nicon:: 📚\n\n- blok\n");
    assert_eq!(icon(&f).1, "📚");
}

#[test]
fn set_the_cover() {
    let mut f = fixture("---\na: 1\n---\nTekst\n");
    let path = f.host.save_attachment("Mój kot.png", &png());
    f.page.handle_host_event(&HostEvent::IndexChanged);
    f.pump();
    assert!(f.page.set_page_cover(&path).ok);
    let mut link = f.host.link_target(&path, PAGE);
    if link.is_empty() {
        link = path.clone();
    }
    assert_eq!(
        f.text(),
        format!("---\na: 1\nbanner: \"![[{link}]]\"\n---\nTekst\n")
    );
    assert_eq!(cover(&f).state, "ready");
    // Its position: one line more, two decimals.
    assert!(f.page.set_page_cover_position(0.333).ok);
    assert!(f.text().contains("\nbanner_y: 0.33\n"));
    assert_eq!(cover(&f).position, 0.33);
    // Removed with its position: the text as it was.
    assert!(f.page.set_page_cover("").ok);
    assert_eq!(f.text(), "---\na: 1\n---\nTekst\n");
    assert_eq!(cover(&f).kind, "");
}

#[test]
fn web_cover_is_fetched_only_when_allowed() {
    let url = "https://example.com/góry.png";
    let mut f = fixture("Tekst\n");
    f.host.set_web_picture(url, &png());
    assert!(f.page.set_page_cover(url).ok);
    assert_eq!(f.text(), format!("---\nbanner: {url}\n---\nTekst\n"));
    assert_eq!(cover(&f).kind, "web");
    assert_eq!(cover(&f).state, "ask");
    assert_eq!(cover(&f).host, "example.com");
    assert_eq!(f.host.web_fetches(), 0);
    f.host.load_web_picture(url, false); // showWebPicture
    f.pump();
    f.host.complete_fetches();
    f.pump();
    assert_eq!(cover(&f).state, "ready");
    assert!(!cover(&f).url.is_empty());
    assert_eq!(f.host.web_fetches(), 1);
}

#[test]
fn source_mode_follows() {
    let mut f = fixture("Tekst\n");
    f.page.set_source_mode(true);
    assert!(f.page.set_page_icon("emoji", "🌱").ok);
    assert_eq!(f.page.source_text(), "---\nicon: 🌱\n---\nTekst\n");
    assert_eq!(icon(&f).1, "🌱");
    // Typed in the source: the look follows when the source is left.
    f.page.set_source_text("---\nicon: 🌳\n---\nTekst\n");
    f.page.set_source_mode(false);
    assert_eq!(icon(&f).1, "🌳");
}

#[test]
fn content_edit_is_one_step() {
    // applyContentEdit (a database view's cell on this page): one undo step, false when nothing
    // changed; in source mode the source text.
    let content = "---\nstatus: a\n---\n- Zażółć\n- gęślą\n";
    let mut f = fixture(content);
    assert!(!f.page.apply_content_edit(|t| t.to_owned()));
    assert!(!f.page.can_undo());
    assert!(f.page.apply_content_edit(|t| t.replace("gęślą", "jaźń 🦕")));
    assert_eq!(f.text(), "---\nstatus: a\n---\n- Zażółć\n- jaźń 🦕\n");
    assert_eq!(f.file(), f.text());
    f.page.undo();
    assert_eq!(f.text(), content);
    f.page.set_source_mode(true);
    assert!(f.page.apply_content_edit(|t| format!("{t}- nowy\n")));
    assert_eq!(f.page.source_text(), format!("{content}- nowy\n"));
    f.page.set_source_mode(false);
    assert_eq!(f.text(), format!("{content}- nowy\n"));
}

/// `highlightTheEditedText` (the C++ rows' UTF-16 positions as bytes of the edit text).
#[test]
fn highlight_the_edited_text() {
    let mut f = fixture("- Zażółć gęślą jaźń\n");
    let at = |f: &Fixture, units: isize| common::u8at(&f.page.blocks().edit_text_at(0), units);
    let marked = |f: &Fixture, from: isize, to: isize| {
        f.page.blocks().edit_text_at(0)[from as usize..to as usize].to_owned()
    };
    f.page.start_editing(0, 0);
    let r = f.page.set_highlight(0, at(&f, 7), at(&f, 12), "red");
    assert!(r.changed);
    let red = "<mark style=\"background: #FF5582A6;\">";
    assert_eq!(f.text(), format!("- Zażółć {red}gęślą</mark> jaźń\n"));
    assert_eq!(marked(&f, r.from, r.to), "gęślą"); // 5 UTF-16 units in the C++
    // Recoloured to the default: `==`.
    let r = f.page.set_highlight(0, r.from, r.to, "default");
    assert!(r.changed);
    assert_eq!(f.text(), "- Zażółć ==gęślą== jaźń\n");
    // Removed.
    let r = f.page.set_highlight(0, at(&f, 10), at(&f, 10), "");
    assert!(r.changed);
    assert_eq!(f.text(), "- Zażółć gęślą jaźń\n");
    // Each one undo step.
    f.page.undo();
    assert_eq!(f.text(), "- Zażółć ==gęślą== jaźń\n");
    f.page.undo();
    assert_eq!(f.text(), format!("- Zażółć {red}gęślą</mark> jaźń\n"));
    f.page.undo();
    assert_eq!(f.text(), "- Zażółć gęślą jaźń\n");
    // A selection cutting a highlight's marker: refused, said so.
    let wrapped = f.page.set_highlight(0, 0, at(&f, 3), "red");
    assert!(wrapped.changed);
    let r = f.page.set_highlight(0, wrapped.from, wrapped.to, "");
    assert!(r.changed);
    assert_eq!(f.text(), "- Zażółć gęślą jaźń\n");
    assert!(
        f.page
            .set_highlight(0, at(&f, 7), at(&f, 12), "default")
            .changed
    );
    let r = f.page.set_highlight(0, at(&f, 5), at(&f, 11), "red");
    assert!(!r.changed);
    assert!(r.refused);
    assert_eq!(f.text(), "- Zażółć ==gęślą== jaźń\n");
    let a = at(&f, 10);
    f.page.set_highlight(0, a, a, "");
    // Refused: an unknown colour, a bad row.
    assert!(!f.page.set_highlight(0, 0, at(&f, 3), "czerwony").changed);
    assert!(!f.page.set_highlight(7, 0, 3, "red").changed);
    assert_eq!(f.text(), "- Zażółć gęślą jaźń\n");
}

/// `linksShowThePageIcon`.
#[test]
fn links_show_the_page_icon() {
    let mut f = fixture("- Zobacz [[Dom]] i [[Inna]]\n");
    f.host.set_file("Dom.md", "---\nicon: 🏠\n---\nTekst\n");
    f.host.set_file("Inna.md", "Tekst\n");
    f.page.handle_host_event(&HostEvent::IndexChanged);
    f.pump();
    let html = f.row(0).html;
    assert!(html.contains("🏠</a>&nbsp;"), "{html}");
    assert_eq!(html.matches("🏠").count(), 1);
}
