//! Attachments, pictures from the internet, PDFs, drawings and the `embeds` role
//! (`tst_editor_controller.cpp`: webPictures … drawingEmbedsFollowTheirFile).
//!
//! What the C++ tests wrote into a `QTemporaryDir` are files of the fake host's device map here
//! (`set_local_file`), their URLs `file://` as `QUrl::fromLocalFile` gives them; where the C++
//! read an asset's file back (`assetUrl(path).toLocalFile()`) the fake's bytes are read
//! (`asset`). Positions are the C++ rows' UTF-16 positions as byte offsets.

mod common;
mod embeds_common;

use std::rc::Rc;

use brulion_app_editor::blocktext::filter_slash_commands;
use brulion_app_editor::clipboard::{MemoryClipboard, MimeData, set_clipboard};
use brulion_app_editor::controller::PageController;
use brulion_app_editor::controller::attachments::{
    PickedFile, PreparedBackdrop, local_file_url, with_urls,
};
use brulion_app_editor::controller::links::LinkAction;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::{EditorHost, HostEvent, PdfThumbnail, ValueMap};
use brulion_drawing::backdrop::{
    BackdropImage, BackdropSource, backdrop_source, new_drawing_on_backdrop,
};
use brulion_drawing::edit::random_edit_stamp;
use brulion_drawing::model::{Drawing, Element, read_drawing};
use brulion_drawing::palette::PaperTheme;
use brulion_drawing::stroke::StrokePoint;
use brulion_drawing::svgwrite::to_svg;
use brulion_markdown::Value;
use embeds_common::*;

const DIR: &str = "/tmp/brulion-test";

fn route_str(route: &ValueMap, key: &str) -> String {
    st(route, key)
}

fn last_route(f: &Fixture) -> ValueMap {
    f.host.last_route().map(|r| r.0).unwrap_or_default()
}

/// `preparedBackdrop()`: a picture's raster (a PNG header of that size) ready for a drawing.
fn prepared(path: &str, page: i32, name: &str, width: i32, height: i32) -> PreparedBackdrop {
    PreparedBackdrop {
        bytes: png_of_size(width as u32, height as u32),
        mime_type: "image/png".into(),
        width,
        height,
        path: path.into(),
        page,
        name: name.into(),
        ..PreparedBackdrop::default()
    }
}

fn prepared_backdrop(path: &str, page: i32, name: &str) -> PreparedBackdrop {
    prepared(path, page, name, 240, 135)
}

// --- Pictures from the internet ----------------------------------------------------------------

#[test]
fn web_pictures() {
    let kot = "https://example.com/zdj%C4%99cia/kot.jpg";
    let pies = "https://example.com/pies";
    let brak = "https://example.com/brak.png";
    let mut f = Fixture::new(&format!(
        "- ![Mój kot]({kot})\n- Pies: ![]({pies}) i tekst\n- ![]({brak})\n- `![kod]({kot})` ![kot]({kot})\n"
    ));
    f.host.set_web_picture(kot, PNG_1X1);
    f.host.set_web_picture(pies, PNG_1X1);
    f.host.set_web_picture(brak, b"<html>404</html>");
    assert_eq!(f.page.web_picture_urls(), vec![kot, pies, brak]);
    // Nothing is fetched by showing the page: each picture waits for "Show".
    let e = f.embed(0, 0);
    assert!(bo(&e, "web"));
    assert_eq!(st(&e, "state"), "ask");
    assert_eq!(st(&e, "host"), "example.com");
    assert_eq!(st(&e, "name"), "example.com › kot.jpg");
    assert_eq!(st(&e, "alt"), "Mój kot");
    assert!(st(&e, "url").is_empty());
    assert!(f.model().only_embeds_at(0));
    assert_eq!(f.host.web_fetches(), 0);
    // "Show": loading, then the cached file.
    f.changed_rows();
    f.page.show_web_picture(kot);
    f.pump();
    assert_eq!(st(&f.embed(0, 0), "state"), "loading");
    f.complete_fetches();
    assert_eq!(st(&f.embed(0, 0), "state"), "ready");
    let e = f.embed(0, 0);
    assert!(st(&e, "url").starts_with("webcache:"), "{e:?}"); // (the C++: a local file)
    assert_eq!(int(&e, "width"), 1);
    assert_eq!(int(&e, "height"), 1);
    assert!(!f.changed_rows().is_empty());
    assert_eq!(f.host.web_fetches(), 1);
    assert_eq!(st(&f.embed(1, 0), "state"), "ask");
    // The "always" setting: the others load when asked for.
    f.host.set_web_pictures_shown(true);
    f.pump();
    assert_eq!(st(&f.embed(1, 0), "state"), "loading");
    assert_eq!(st(&f.embed(2, 0), "state"), "loading");
    f.complete_fetches();
    assert_eq!(st(&f.embed(1, 0), "state"), "ready");
    assert_eq!(st(&f.embed(2, 0), "state"), "failed");
    f.host.set_web_pictures_shown(false);
    f.pump();
    // Download one picture: an attachment, every picture of that URL points at it (not the one in
    // code), one undo step.
    let before = f.text();
    f.downloaded();
    assert_eq!(f.page.download_web_pictures(kot), 1);
    assert_eq!(f.downloaded(), vec![(1, Vec::<String>::new())]); // cached: at once
    assert_eq!(
        f.text(),
        format!(
            "- ![Mój kot](assets/kot.png)\n- Pies: ![]({pies}) i tekst\n- ![]({brak})\n- `![kod]({kot})` ![kot](assets/kot.png)\n"
        )
    );
    assert!(!bo(&f.embed(0, 0), "web"));
    f.page.undo();
    assert_eq!(f.text(), before);
    f.page.redo();
    assert!(f.text().contains("assets/kot.png"));
    // The rest of the page: the failing one is named, the others stored.
    assert_eq!(f.page.download_web_pictures(""), 2);
    f.complete_fetches();
    assert_eq!(
        f.downloaded(),
        vec![(1, vec!["example.com › brak.png".to_owned()])]
    );
    assert!(f.text().contains("- Pies: ![](assets/pies.png) i tekst"));
    assert!(f.text().contains(brak));
    assert_eq!(f.page.web_picture_urls(), vec![brak]);
    // A URL not on the page: nothing; source mode: refused (-1, not "no pictures").
    assert_eq!(
        f.page.download_web_pictures("https://example.com/inny.png"),
        0
    );
    f.page.set_source_mode(true);
    assert_eq!(f.page.download_web_pictures(""), -1);
    assert_eq!(f.page.download_web_pictures(brak), -1);
    assert_eq!(f.page.web_picture_downloads(), 0);
}

#[test]
fn insert_web_picture() {
    let mut f = Fixture::new("- Zdjęcie /obraz\n\n| a |\n| --- |\n| 1 |\n");
    let r = f.page.apply_slash_command(0, 9, 15, "webImage");
    assert_eq!(r.action, "webImage");
    assert_eq!(f.edit(0), "Zdjęcie ");
    assert!(f.page.is_web_picture_url(" https://example.com/a.png "));
    assert!(!f.page.is_web_picture_url("example.com/a.png"));
    // Not a web address: nothing.
    assert_eq!(
        f.page
            .insert_web_picture(0, 9, 9, "assets/a.png", false)
            .row,
        -1
    );
    // At the caret, as a picture to be shown when asked.
    let r = f
        .page
        .insert_web_picture(0, 9, 9, " https://example.com/kot.jpg ", false);
    assert_eq!(r.row, 0);
    assert_eq!(f.edit(0), "Zdjęcie ![](https://example.com/kot.jpg)");
    assert_eq!(st(&f.embed(0, 0), "state"), "ask");
    // Blanks and parentheses: between angle brackets; with the download right away.
    let odd = "https://example.com/mój kot (1).png";
    f.host.set_web_picture(odd, PNG_1X1);
    f.downloaded();
    let r = f.page.insert_web_picture(1, 0, 0, odd, true); // a table: a block after it
    assert_eq!(r.row, 2);
    assert_eq!(f.edit(2), "![](<https://example.com/mój kot (1).png>)");
    f.complete_fetches();
    assert_eq!(f.downloaded(), vec![(1, Vec::<String>::new())]);
    assert_eq!(f.edit(2), "![](<assets/mój%20kot%20%281%29.png>)");
}

#[test]
fn web_picture_removed_while_fetched() {
    let url = "https://example.com/a.png";
    let mut f = Fixture::new(&format!("- ![a]({url})\n- tekst\n"));
    f.host.set_web_picture(url, PNG_1X1);
    assert_eq!(f.page.download_web_pictures(""), 1);
    assert_eq!(f.host.web_fetches(), 1); // fetched even though pictures are not shown
    f.page.set_body(0, "już bez zdjęcia");
    f.downloaded();
    f.complete_fetches();
    let done = f.downloaded();
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].0, 0);
    assert_eq!(done[0].1.len(), 1);
    assert_eq!(f.host.attachment_count(), 0); // nothing to point at it: no file left behind
}

#[test]
fn web_picture_format_from_the_host() {
    // The browser build hands out data: URLs: the format comes from the host, not from the URL's
    // file name — nor from the web address (an SVG badge without ".svg").
    let kot = "https://example.com/kot.png";
    let badge = "https://img.example.com/badge/build-passing";
    let mut f = Fixture::new(&format!("- ![kot]({kot})\n- ![]({badge})\n"));
    f.host.set_web_picture(kot, PNG_1X1);
    f.host.set_web_picture_text(
        badge,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"90\" height=\"20\"/>",
    );
    f.host.set_web_picture_data_urls(true);
    f.page.show_web_picture(kot);
    f.page.show_web_picture(badge);
    f.complete_fetches();
    let e = f.embed(0, 0);
    assert_eq!(st(&e, "state"), "ready");
    assert!(st(&e, "url").starts_with("data:"));
    assert_eq!(st(&e, "format"), "PNG");
    assert!(bo(&e, "decodable"));
    let e = f.embed(1, 0);
    assert_eq!(st(&e, "state"), "ready");
    assert_eq!(st(&e, "format"), "SVG");
    f.host.set_web_picture_data_urls(false);
    f.page.blocks_mut().web_picture_changed("");
    let e = f.embed(1, 0);
    assert!(st(&e, "url").starts_with("webcache:"));
    assert_eq!(st(&e, "format"), "SVG");
    assert_eq!((int(&e, "width"), int(&e, "height")), (90, 20)); // (read from the cached file)
}

#[test]
fn web_picture_escaped_destination() {
    // `\_` and `\(` in the destination: the picture is named as parsed (a_b(1).png), its row
    // follows the host's state, and storing it rewrites the destination as written.
    let url = "https://example.com/a_b(1).png";
    let mut f = Fixture::new(
        "- Zdjęcie ![żółw](https://example.com/a\\_b\\(1\\).png \"https://example.com/a_b(1).png\")\n",
    );
    f.host.set_web_picture(url, PNG_1X1);
    assert_eq!(f.page.web_picture_urls(), vec![url]);
    assert_eq!(st(&f.embed(0, 0), "state"), "ask");
    f.page.show_web_picture(url);
    f.complete_fetches();
    assert_eq!(st(&f.embed(0, 0), "state"), "ready");
    f.downloaded();
    assert_eq!(f.page.download_web_pictures(url), 1);
    assert_eq!(f.downloaded(), vec![(1, Vec::<String>::new())]);
    assert_eq!(
        f.text(),
        "- Zdjęcie ![żółw](assets/a_b%281%29.png \"https://example.com/a_b(1).png\")\n"
    );
    assert_eq!(f.host.attachment_count(), 1);
    assert!(f.page.web_picture_urls().is_empty());
}

#[test]
fn web_pictures_in_code_stay() {
    // Pictures in code, formulas and HTML are text: never fetched, stored or rewritten.
    let url = "https://example.com/kot.png";
    let content = format!(
        "- ![kot]({url})\n\n~~~markdown\n![]({url})\n~~~\n\n```\n![]({url})\n```\n\n<div>\n![]({url})\n</div>\n"
    );
    let mut f = Fixture::new(&content);
    f.host.set_web_picture(url, PNG_1X1);
    assert_eq!(f.page.web_picture_urls(), vec![url]);
    assert_eq!(f.page.download_web_pictures(""), 1);
    f.complete_fetches();
    assert_eq!(f.downloaded(), vec![(1, Vec::<String>::new())]);
    assert_eq!(
        f.text(),
        format!(
            "- ![kot](assets/kot.png)\n{}",
            &content[content.find('\n').unwrap() + 1..]
        )
    );
    assert!(f.page.web_picture_urls().is_empty());
    // Only a block showing pictures is no picture of the page: code alone has none.
    let mut code = Fixture::new(&format!("~~~\n![]({url})\n~~~\n"));
    assert!(code.page.web_picture_urls().is_empty());
    assert_eq!(code.page.download_web_pictures(url), 0);
}

#[test]
fn web_picture_finished_in_source_mode() {
    // The fetch ends while the page is shown as source: the blocks are not what is saved, so the
    // picture is not stored (named as failed) and no attachment is left behind.
    let url = "https://example.com/kot.png";
    let mut f = Fixture::new(&format!("- ![kot]({url})\n"));
    f.host.set_web_picture(url, PNG_1X1);
    assert_eq!(f.page.download_web_pictures(""), 1);
    f.page.set_source_mode(true);
    f.page
        .set_source_text(&format!("- ![kot]({url}) dopisane w źródle\n"));
    f.downloaded();
    f.complete_fetches();
    assert_eq!(
        f.downloaded(),
        vec![(0, vec!["example.com › kot.png".to_owned()])]
    );
    assert_eq!(f.host.attachment_count(), 0);
    f.page.set_source_mode(false);
    assert_eq!(f.text(), format!("- ![kot]({url}) dopisane w źródle\n"));
}

#[test]
fn web_pictures_already_being_stored() {
    // "Save all" while the page's only picture is already on its way: counted, not "none".
    let url = "https://example.com/kot.png";
    let mut f = Fixture::new(&format!("- ![kot]({url})\n"));
    f.host.set_web_picture(url, PNG_1X1);
    assert_eq!(f.page.download_web_pictures(url), 1);
    assert_eq!(f.page.download_web_pictures(""), 1);
    assert_eq!(f.page.web_picture_downloads(), 1);
    f.downloaded();
    f.complete_fetches();
    assert_eq!(f.downloaded(), vec![(1, Vec::<String>::new())]);
    assert_eq!(f.host.web_fetches(), 1);
    assert_eq!(f.text(), "- ![kot](assets/kot.png)\n");
}

#[test]
fn url_to_picture_and_copying_its_address() {
    // (Rust: urlToPicture and copyWebPictureUrl have no C++ test of their own.)
    let mut f = Fixture::new(
        "- Zobacz https://example.com/żółw.png teraz\n> cytat https://example.com/b.png\n",
    );
    let url = "https://example.com/żółw.png";
    assert_eq!(
        f.page
            .url_to_picture(0, 7, 7 + url.len() as isize, url, false)
            .row,
        0
    );
    assert_eq!(f.edit(0), "Zobacz ![](https://example.com/żółw.png) teraz");
    // Not what is there: nothing.
    assert_eq!(f.page.url_to_picture(0, 0, 5, url, false).row, -1);
    assert_eq!(f.page.url_to_picture(0, 0, 500, url, false).row, -1);
    // A quote shows pictures: in place there too.
    let quote = f.edit(1);
    let at = quote.find("https").unwrap() as isize;
    assert_eq!(
        f.page
            .url_to_picture(1, at, at + 25, "https://example.com/b.png", false)
            .row,
        1
    );
    assert!(f.edit(1).ends_with("![](https://example.com/b.png)"));
    // The clipboard.
    set_clipboard(None); // (the fixture's)
    assert!(!f.page.copy_web_picture_url(url)); // no clipboard
    let clipboard = Rc::new(MemoryClipboard::new());
    set_clipboard(Some(clipboard.clone()));
    assert!(f.page.copy_web_picture_url(url));
    clipboard.set_refuses(true);
    assert!(!f.page.copy_web_picture_url("https://example.com/inny.png"));
    set_clipboard(None);
}

// --- Attachments ---------------------------------------------------------------------------------

#[test]
fn attachments() {
    let mut f = Fixture::new("- Szkic łazienki\n\n| a |\n| --- |\n| 1 |\n");
    // Into the text at the caret, with spaces around the embed.
    f.page.start_editing(0, 5);
    let r = f
        .page
        .insert_attachment(0, 5, 5, "plan piętra.png", b"\x89PNG");
    assert_eq!(r.row, 0);
    assert_eq!(f.edit(0), "Szkic ![[plan piętra.png]] łazienki");
    assert_eq!(r.cursor, 27); // (UTF-16: 26)
    assert_eq!(f.page.cursor_position(), 27);
    assert_eq!(f.embeds(0).len(), 1);
    f.page.undo();
    assert_eq!(f.edit(0), "Szkic łazienki");
    // Not into a table: a block of its own after it.
    let table = 1;
    assert_eq!(f.model().view_at(table), "table");
    let r = f
        .page
        .insert_attachment(table as isize, 0, 0, "zdjęcie.jpg", b"JPEG");
    assert_eq!(r.row, table as isize + 1);
    assert_eq!(f.edit(table + 1), "![[zdjęcie.jpg]]");
    assert_eq!(f.page.editing_row(), -1);
    // A name that would find another file is embedded by its path.
    assert_eq!(
        f.page.embed_for("assets/plan piętra.png"),
        "![[plan piętra.png]]"
    );
    f.host
        .set_file("plan piętra.png.md", "- strona o tej nazwie\n");
    assert_eq!(
        f.page.embed_for("assets/plan piętra.png"),
        "![[assets/plan piętra.png]]"
    );
    // Saving fails: nothing inserted, a signal for the message.
    f.failed();
    let r = f.page.insert_attachment(0, 0, 0, "pusty.png", b"");
    assert_eq!(r.row, -1);
    assert_eq!(f.failed(), vec!["pusty.png"]);
    // Files (drops, pickers): stored and embedded, after the block or in the edited text.
    let a = format!("{DIR}/żółw.png");
    let b = format!("{DIR}/umowa najmu.pdf");
    f.host.set_local_file(&a, b"dane");
    f.host.set_local_file(&b, b"dane");
    let (ua, ub, missing) = (
        local_file_url(&a),
        local_file_url(&b),
        local_file_url(&format!("{DIR}/brak.png")),
    );
    let r = f.page.insert_files_after(0, &[&ua, &ub, &missing]);
    assert_eq!(r.count, 2);
    assert_eq!(
        f.edit(r.caret.row as usize),
        "![[żółw.png]] ![[umowa najmu.pdf]]"
    );
    assert_eq!(f.failed(), vec!["brak.png"]); // the missing file
    f.page.insert_files(0, -1, -1, &[&ua]);
    assert!(f.edit(0).contains("![[żółw"), "{}", f.edit(0));
    // At the end of an empty page.
    let mut empty = Fixture::new("");
    empty.host.set_local_file(&a, b"dane");
    empty.page.insert_files_after(-1, &[&ua]);
    assert!(
        empty.text().starts_with("- ![[żółw.png]]"),
        "{}",
        empty.text()
    );
}

/// The browser's pick of pictures: what the receiver does with the picked files — skipped and
/// empty ones refused with the others still inserted, names as the browser reports them, the
/// block moved or deleted while the picker was open, one undo step for all.
#[test]
fn picture_receiver() {
    #[allow(clippy::type_complexity)]
    let rows: &[(&str, &str, isize, isize, &str, &[&str], &str, &[&str])] = &[
        (
            "trzy obrazy, jeden za duży",
            "- Szkic łazienki\n",
            0,
            5,
            "",
            &[
                "r|żółw.png|PNG1",
                "L|ogromne zdjęcie.jpg|",
                "r|plan piętra.png|PNG2",
            ],
            "- Szkic ![[żółw.png]] ![[plan piętra.png]] łazienki\n",
            &["ogromne zdjęcie.jpg"],
        ),
        (
            "ponad sumę wyboru",
            "- Szkic\n",
            0,
            -1,
            "",
            &["r|a.png|A", "T|b.png|", "T|ćma.png|"],
            "- Szkic ![[a.png]]\n",
            &["b.png", "ćma.png"],
        ),
        (
            "pusty, bez nazwy, ze ścieżką, ze spacjami",
            "- Zdjęcia:\n",
            0,
            -1,
            "",
            &[
                "r||GIF8",
                "r|pusty.png|",
                "r|katalog/łąka.webp|RIFF",
                "r|  spacje.png  |PNG",
            ],
            "- Zdjęcia: ![[Attachment]] ![[łąka.webp]] ![[spacje.png]]\n",
            &["pusty.png"],
        ),
        (
            "blok przesunięty",
            "- pierwszy\n- drugi\n",
            1,
            5,
            "insert above",
            &["r|źrebię.png|PNG"],
            "- pierwszy\n- wstawiony\n- drugi ![[źrebię.png]]\n",
            &[],
        ),
        (
            "blok usunięty",
            "- pierwszy\n- drugi\n",
            1,
            2,
            "delete",
            &["r|źrebię.png|PNG", "r|żaba.png|PNG"],
            "- pierwszy\n- ![[źrebię.png]] ![[żaba.png]]\n",
            &[],
        ),
        (
            "żaden nie wszedł",
            "- Szkic\n",
            0,
            -1,
            "",
            &["L|film.mp4|", "T|zdjęcie.jpg|"],
            "- Szkic\n",
            &["film.mp4", "zdjęcie.jpg"],
        ),
        ("anulowany", "- Szkic\n", 0, -1, "", &[], "- Szkic\n", &[]),
    ];
    for &(name, content, row, at, change, picked, expected, failed) in rows {
        let mut f = Fixture::new(content);
        let receive = f.page.picture_receiver(row, at, at);
        if change == "insert above" {
            assert!(f.page.insert_block_after(row - 1, "wstawiony") >= 0);
        } else if change == "delete" {
            f.page.delete_block(row);
        }
        let before_pick = f.text();
        let attachments_before = f.host.attachment_count();
        let mut files = Vec::new();
        let mut read = 0;
        for entry in picked {
            let parts: Vec<&str> = entry.split('|').collect();
            assert_eq!(parts.len(), 3);
            let mut file = PickedFile {
                name: parts[1].into(),
                too_large: parts[0] == "L",
                over_total: parts[0] == "T",
                ..PickedFile::default()
            };
            file.size = if file.too_large {
                300 * 1024 * 1024
            } else {
                parts[2].len() as u64
            };
            if file.is_read() {
                file.data = parts[2].as_bytes().to_vec();
            }
            if file.is_read() && !file.data.is_empty() {
                read += 1;
            }
            files.push(file);
        }
        f.failed();
        f.page.receive_picked(&receive, &files);
        assert_eq!(f.text(), expected, "{name}");
        assert_eq!(f.failed(), failed, "{name}");
        // Only the read pictures were stored; the skipped ones never reached the notebook.
        assert_eq!(
            f.host.attachment_count() - attachments_before,
            read,
            "{name}"
        );
        // All of them in one step.
        if expected != before_pick {
            f.page.undo();
            assert_eq!(f.text(), before_pick, "{name}");
        }
        // A second answer (none should come) changes nothing: the block is no longer tracked.
        let after = f.text();
        if !files.is_empty() && read > 0 {
            f.page.receive_picked(&receive, &[]);
            assert_eq!(f.text(), after, "{name}");
        }
    }
}

#[test]
fn file_link_slash_command() {
    let mut f = Fixture::new("- Umowa /plik\n");
    let r = f.page.apply_slash_command(0, 6, 11, "fileLink");
    assert_eq!(r.action, "fileLink");
    assert_eq!(f.text(), "- Umowa \n");
    assert_eq!(r.cursor, 6);
    assert!(!f.page.pick_file_links_in_browser(0, 0, 0)); // a file dialog outside the browser
}

#[test]
fn insert_file_links() {
    #[allow(clippy::type_complexity)]
    let rows: &[(&str, &str, isize, isize, &[&str], &str, &[&str])] = &[
        (
            "w tekście",
            "- Umowa najmu\n",
            0,
            5,
            &["żółta umowa.docx"],
            "- Umowa [[żółta umowa.docx]] najmu\n",
            &[],
        ),
        (
            "kilka plików, każdy typ",
            "- Pliki: \n",
            0,
            7,
            &["dane.zip", "zdjęcie.png", "wykład.pdf", "film.mp4"],
            "- Pliki: [[dane.zip]] [[zdjęcie.png]] [[wykład.pdf]] [[film.mp4]]\n",
            &[],
        ),
        (
            "notatka z zewnątrz",
            "- Zobacz \n",
            0,
            7,
            &["Żółw.md"],
            "- Zobacz [[Żółw]]\n",
            &[],
        ),
        (
            "brakujący plik",
            "- Tekst\n",
            0,
            -1,
            &["!brak.docx", "jest.docx"],
            "- Tekst [[jest.docx]]\n",
            &["brak.docx"],
        ),
        (
            "tylko brakujący",
            "- Tekst\n",
            0,
            -1,
            &["!brak.docx"],
            "- Tekst\n",
            &["brak.docx"],
        ),
        (
            "blok usunięty: na końcu strony",
            "- Tekst\n",
            -1,
            -1,
            &["raport.xlsx"],
            "- Tekst\n- [[raport.xlsx]]\n",
            &[],
        ),
    ];
    for &(name, content, row, at, files, expected, failed) in rows {
        let mut f = Fixture::new(content);
        let mut urls = Vec::new();
        let mut present = 0;
        for entry in files {
            let missing = entry.starts_with('!');
            let path = format!("{DIR}/{}", entry.trim_start_matches('!'));
            if !missing {
                f.host.set_local_file(&path, b"dane");
                present += 1;
            }
            urls.push(local_file_url(&path));
        }
        let urls: Vec<&str> = urls.iter().map(String::as_str).collect();
        let before = f.text();
        f.failed();
        let r = f.page.insert_file_links(row, at, at, &urls);
        assert_eq!(r.count, present, "{name}");
        assert_eq!(f.text(), expected, "{name}");
        assert_eq!(f.failed(), failed, "{name}");
        if expected != before {
            f.page.undo();
            assert_eq!(f.text(), before, "{name}");
        }
        // Not a file: refused, nothing inserted.
        assert_eq!(
            f.page
                .insert_file_links(row, at, at, &["https://example.org/a.pdf"])
                .caret
                .row,
            -1,
            "{name}"
        );
        assert_eq!(f.text(), before, "{name}");
    }
}

#[test]
fn link_to_file() {
    let f = Fixture::new("- Tekst\n");
    assert_eq!(
        f.host.save_attachment("umowa.docx", b"a"),
        "assets/umowa.docx"
    );
    assert_eq!(f.page.link_to_file("assets/umowa.docx"), "[[umowa.docx]]");
    // The same name in a folder with a shorter path: the bare name now reaches that one, so the
    // first file needs its path.
    f.host.set_file("inne/umowa.docx", "b");
    assert_eq!(f.page.link_to_file("inne/umowa.docx"), "[[umowa.docx]]");
    assert_eq!(
        f.page.link_to_file("assets/umowa.docx"),
        "[[assets/umowa.docx]]"
    );
    // Names no wiki link can hold (a file of the notebook keeps its name): a Markdown link.
    f.host.set_file("assets/C#.pdf", "c");
    f.host.set_file("assets/a|b [v2].txt", "d");
    assert_eq!(
        f.page.link_to_file("assets/C#.pdf"),
        "[C#.pdf](assets/C%23.pdf)"
    );
    assert_eq!(
        f.page.link_to_file("assets/a|b [v2].txt"),
        "[a|b \\[v2\\].txt](assets/a%7Cb%20%5Bv2%5D.txt)"
    );
    // Not indexed yet: its path.
    assert_eq!(
        f.page.link_to_file("assets/nowy.bin"),
        "[[assets/nowy.bin]]"
    );
}

/// The browser's pick for "/File…": as picture_receiver, linked, with the same file reused.
#[test]
fn file_link_receiver() {
    let mut f = Fixture::new("- Pierwszy\n- Drugi\n");
    let receive = f.page.file_link_receiver(1, 2, 2);
    assert!(f.page.insert_block_after(0, "wstawiony") >= 0); // the block moves meanwhile
    let before = f.text();
    let read = PickedFile {
        name: "katalog/łąka.docx".into(),
        data: b"dane".to_vec(),
        size: 4,
        ..PickedFile::default()
    };
    let large = PickedFile {
        name: "film.mp4".into(),
        too_large: true,
        size: 300 * 1024 * 1024,
        ..PickedFile::default()
    };
    let empty = PickedFile {
        name: "pusty.txt".into(),
        ..PickedFile::default()
    };
    f.failed();
    f.page.receive_picked(&receive, &[read, large, empty]);
    assert_eq!(
        f.text(),
        "- Pierwszy\n- wstawiony\n- Dr [[łąka.docx]] ugi\n"
    );
    assert_eq!(f.failed().len(), 2);
    f.page.undo();
    assert_eq!(f.text(), before);
    // Cancelled: nothing.
    let cancelled = f.page.file_link_receiver(0, -1, -1);
    f.page.receive_picked(&cancelled, &[]);
    assert_eq!(f.text(), before);
}

/// The browser's picker as the host offers it (Rust: through the host and back).
#[test]
fn browser_picker_answers_through_the_host() {
    struct Browser(
        FakeEditorHost,
        std::cell::RefCell<Vec<(Vec<String>, u64, u64)>>,
    );
    impl EditorHost for Browser {
        fn read(&self, path: &str) -> Option<String> {
            self.0.read(path)
        }
        fn write(&self, path: &str, content: &str) -> bool {
            self.0.write(path, content)
        }
        fn suggest_pages(
            &self,
            p: &str,
            l: usize,
        ) -> Vec<brulion_app_editor::host::PageSuggestion> {
            self.0.suggest_pages(p, l)
        }
        fn suggest_blocks(
            &self,
            t: &str,
            l: usize,
        ) -> Vec<brulion_app_editor::host::BlockSuggestion> {
            self.0.suggest_blocks(t, l)
        }
        fn suggest_tags(&self, p: &str, l: usize) -> Vec<brulion_app_editor::host::TagSuggestion> {
            self.0.suggest_tags(p, l)
        }
        fn resolve_link(&self, t: &str, from: &str) -> String {
            self.0.resolve_link(t, from)
        }
        fn link_target(&self, path: &str, from: &str) -> String {
            self.0.link_target(path, from)
        }
        fn block_text(&self, id: &str) -> String {
            self.0.block_text(id)
        }
        fn ensure_block_id(&self, path: &str, line: usize) -> String {
            self.0.ensure_block_id(path, line)
        }
        fn templates(&self) -> Vec<brulion_app_editor::host::TemplateInfo> {
            self.0.templates()
        }
        fn asset_url(&self, path: &str) -> String {
            self.0.asset_url(path)
        }
        fn save_attachment(&self, name: &str, data: &[u8]) -> String {
            self.0.save_attachment(name, data)
        }
        fn now(&self) -> jiff::civil::DateTime {
            self.0.now()
        }
        fn vault_config(&self) -> ValueMap {
            self.0.vault_config()
        }
        fn navigate(&self, route: &ValueMap, new_pane: bool) {
            self.0.navigate(route, new_pane)
        }
        fn open_url(&self, url: &str) {
            self.0.open_url(url)
        }
        fn open_files_in_browser(&self, filters: &[String], max: u64, total: u64) -> bool {
            self.1.borrow_mut().push((filters.to_vec(), max, total));
            true
        }
    }
    let host = Rc::new(Browser(FakeEditorHost::new(), Default::default()));
    host.0.set_file(PAGE, "- Szkic\n- Pliki\n");
    let mut page = PageController::new();
    page.set_now(NOW);
    page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    page.set_path(PAGE);
    assert!(page.pick_image_in_browser(0, -1, -1));
    let asked = host.1.borrow().clone();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].0[0].starts_with("Pictures (*.png "));
    assert_eq!(
        (asked[0].1, asked[0].2),
        (200 * 1024 * 1024, 512 * 1024 * 1024)
    );
    page.browser_files_picked(&[PickedFile {
        name: "żółw.png".into(),
        data: b"PNG".to_vec(),
        size: 3,
        ..PickedFile::default()
    }]);
    assert_eq!(page.text(), "- Szkic ![[żółw.png]]\n- Pliki\n");
    // Answered once: a second answer goes nowhere.
    page.browser_files_picked(&[PickedFile {
        name: "a.png".into(),
        data: b"A".to_vec(),
        size: 1,
        ..PickedFile::default()
    }]);
    assert_eq!(page.text(), "- Szkic ![[żółw.png]]\n- Pliki\n");
    assert!(page.pick_file_links_in_browser(1, -1, -1));
    assert!(host.1.borrow()[1].0.is_empty()); // any file
    page.browser_files_picked(&[PickedFile {
        name: "umowa.docx".into(),
        data: b"D".to_vec(),
        size: 1,
        ..PickedFile::default()
    }]);
    assert_eq!(
        page.text(),
        "- Szkic ![[żółw.png]]\n- Pliki [[umowa.docx]]\n"
    );
    // A read-only page opens no picker.
    page.set_read_only(true);
    assert!(!page.pick_image_in_browser(0, -1, -1));
    assert_eq!(host.1.borrow().len(), 2);
}

#[test]
fn pasting_pictures() {
    let mut f = Fixture::new("- Zrzut: \n");
    let clipboard = Rc::new(MemoryClipboard::new());
    set_clipboard(Some(clipboard.clone()));
    use brulion_app_editor::clipboard::{Clipboard, ClipboardMode};
    clipboard.set_text("zwykły tekst", ClipboardMode::Clipboard);
    assert!(!f.page.clipboard_has_image());
    assert_eq!(f.page.paste_image(0, 7, 7).row, -1);
    let mut image = MimeData::default();
    image.image_png = Some(png_of_size(40, 20));
    clipboard.set_mime_data(image, ClipboardMode::Clipboard);
    assert!(f.page.clipboard_has_image());
    f.page.start_editing(0, 7);
    let r = f.page.paste_image(0, 7, 7);
    assert_eq!(r.row, 0);
    assert_eq!(f.edit(0), "Zrzut: ![[Pasted image 20261015100000.png]]");
    let embeds = f.embeds(0);
    assert_eq!(embeds.len(), 1);
    assert!(bo(&embeds[0], "image"));
    // A copied picture with its address (a browser's "Copy image"): still a picture; with real
    // text: text.
    let mut with_address = MimeData::text("https://example.com/obraz.png");
    with_address.image_png = Some(png_of_size(4, 4));
    clipboard.set_mime_data(with_address.clone(), ClipboardMode::Clipboard);
    assert!(f.page.clipboard_has_image());
    with_address.text = Some("Zażółć gęślą jaźń".into());
    clipboard.set_mime_data(with_address, ClipboardMode::Clipboard);
    assert!(!f.page.clipboard_has_image());
    // Copied files (a file manager's copy) paste as attachments too.
    let file = format!("{DIR}/skan.pdf");
    f.host.set_local_file(&file, b"%PDF");
    let url = local_file_url(&file);
    clipboard.set_mime_data(
        with_urls(MimeData::default(), &[&url]),
        ClipboardMode::Clipboard,
    );
    assert!(f.page.clipboard_has_image());
    let len = f.edit(0).len() as isize;
    f.page.paste_image(0, len, len);
    assert!(f.edit(0).ends_with("![[skan.pdf]]"), "{}", f.edit(0));
    // A copy with a missing file or a web address is no copy of files.
    let gone = local_file_url(&format!("{DIR}/brak.pdf"));
    clipboard.set_mime_data(
        with_urls(MimeData::default(), &[&url, &gone]),
        ClipboardMode::Clipboard,
    );
    assert!(!f.page.clipboard_has_image());
    clipboard.set_mime_data(
        with_urls(MimeData::default(), &["https://example.com/a.pdf"]),
        ClipboardMode::Clipboard,
    );
    assert!(!f.page.clipboard_has_image());
    set_clipboard(None);
}

#[test]
fn embeds_name_formats_the_device_cannot_decode() {
    // A picture whose format this device has no decoder for is not loaded: the embed names its
    // format instead of "Cannot load".
    let host = Rc::new(FakeEditorHost::new());
    host.set_undecodable_picture_formats(&["webp"]);
    assert_eq!(
        host.save_attachment("łąka.webp", b"RIFF\0\0\0\0WEBPVP8 "),
        "assets/łąka.webp"
    );
    assert_eq!(
        host.save_attachment("plan piętra.png", &png_of_size(40, 30)),
        "assets/plan piętra.png"
    );
    assert_eq!(
        host.save_attachment("zdjęcie.AVIF", b"\0\0\0 ftypavif"),
        "assets/zdjęcie.AVIF"
    );
    assert_eq!(
        host.save_attachment("umowa.pdf", b"%PDF"),
        "assets/umowa.pdf"
    );
    host.set_file(
        PAGE,
        "- Łąka ![[łąka.webp]] i ![[plan piętra.png]], ![[zdjęcie.AVIF]], ![[umowa.pdf]]\n",
    );
    let f = fixture_on(host.clone(), PAGE);
    let embeds = f.embeds(0);
    assert_eq!(embeds.len(), 4);
    assert_eq!(st(&embeds[0], "name"), "łąka.webp");
    assert!(bo(&embeds[0], "image"));
    assert!(!bo(&embeds[0], "decodable"));
    assert_eq!(st(&embeds[0], "format"), "WEBP");
    assert_eq!(int(&embeds[0], "width"), 0); // nothing read from a file nothing can show
    assert!(bo(&embeds[1], "decodable")); // decoded by every build
    assert_eq!(st(&embeds[1], "format"), "PNG");
    assert_eq!(int(&embeds[1], "width"), 40);
    assert_eq!(
        bo(&embeds[2], "decodable"),
        host.can_decode_format("zdjęcie.avif")
    );
    assert_eq!(st(&embeds[2], "format"), "AVIF");
    assert!(!bo(&embeds[3], "image")); // a file: a chip
    assert_eq!(st(&embeds[3], "format"), "");
    // The fake host's default is the device's own decoders.
    assert!(!host.can_decode_picture("assets/łąka.WEBP"));
    host.set_undecodable_picture_formats(&[]);
    assert_eq!(
        host.can_decode_picture("assets/łąka.webp"),
        host.can_decode_format("łąka.webp")
    );
}

#[test]
fn pdf_embeds() {
    // A PDF embed: the thumbnail of its page as the host has it, the fragment's page, never
    // asset_url(); a thumbnail that became ready recomputes only the rows naming it.
    let host = Rc::new(FakeEditorHost::new());
    assert_eq!(
        host.save_attachment("wykład.pdf", b"%PDF-1.4\n"),
        "assets/wykład.pdf"
    );
    host.set_file(PAGE, "- Slajdy ![[wykład.pdf#page=3]]\n- Tekst bez załącznika\n- Inny ![s](assets/wyk%C5%82ad.pdf)\n");
    let mut f = fixture_on(host.clone(), PAGE);
    let first = f.embed(0, 0);
    assert!(bo(&first, "pdf"));
    assert!(!bo(&first, "image"));
    assert_eq!(int(&first, "page"), 3);
    assert_eq!(st(&first, "state"), "loading");
    assert_eq!(st(&first, "name"), "wykład.pdf");
    assert_eq!(st(&first, "path"), "assets/wykład.pdf");
    assert!(!bo(&first, "viewable"));
    assert!(st(&first, "url").is_empty());
    let third = f.embed(2, 0);
    assert!(bo(&third, "pdf"));
    assert_eq!(int(&third, "page"), 1);
    assert_eq!(host.asset_url_asks("assets/wykład.pdf"), 0);
    assert!(
        host.pdf_thumbnail_asks()
            .contains(&"assets/wykład.pdf#3".to_owned())
    );
    assert!(
        host.pdf_thumbnail_asks()
            .contains(&"assets/wykład.pdf#1".to_owned())
    );
    f.changed_rows();
    host.set_pdf_thumbnail(
        "assets/wykład.pdf",
        PdfThumbnail {
            state: "ready".into(),
            url: "file:///tmp/miniatura.png".into(),
            width: 297,
            height: 420,
            pages: 12,
            ..PdfThumbnail::default()
        },
    );
    f.pump();
    assert_eq!(f.changed_rows(), vec![0, 2]);
    let ready = f.embed(0, 0);
    assert_eq!(st(&ready, "state"), "ready");
    assert_eq!(int(&ready, "pages"), 12);
    assert_eq!(int(&ready, "width"), 297);
    assert_eq!(st(&ready, "url"), "file:///tmp/miniatura.png");
    host.set_pdf_viewable(true);
    host.set_pdf_thumbnail(
        "assets/wykład.pdf",
        PdfThumbnail {
            state: "failed".into(),
            error: "PDF chroniony hasłem".into(),
            locked: true,
            ..PdfThumbnail::default()
        },
    );
    f.pump();
    let failed = f.embed(0, 0);
    assert_eq!(st(&failed, "state"), "failed");
    assert!(bo(&failed, "locked"));
    assert!(bo(&failed, "viewable"));
    assert!(st(&failed, "url").is_empty());
    assert_eq!(host.asset_url_asks("assets/wykład.pdf"), 0);
}

#[test]
fn base_embeds() {
    // An Obsidian base embedded in a note: its path and the view named by the fragment; a base not
    // in the notebook stays a file's chip.
    let host = Rc::new(FakeEditorHost::new());
    host.set_text_asset(
        "Biblioteka/Książki.base",
        "views:\n  - type: table\n    name: Czytam\n",
    );
    host.set_file(PAGE, "- Półka ![[Książki.base#Czytam]]\n- Cała ![[Biblioteka/Książki.base]]\n- Brak ![[Zgubiona.base]]\n");
    let f = fixture_on(host, PAGE);
    let shelf = f.embed(0, 0);
    assert!(bo(&shelf, "base"));
    assert!(!bo(&shelf, "image"));
    assert_eq!(st(&shelf, "path"), "Biblioteka/Książki.base");
    assert_eq!(st(&shelf, "view"), "Czytam");
    assert_eq!(st(&shelf, "name"), "Książki.base");
    let whole = f.embed(1, 0);
    assert!(bo(&whole, "base"));
    assert_eq!(st(&whole, "view"), "");
    let missing = f.embed(2, 0);
    assert!(!bo(&missing, "base"));
    assert_eq!(st(&missing, "name"), "Zgubiona.base");
}

#[test]
fn open_pdf() {
    let mut f = Fixture::new("- Wstęp\n- Slajdy ![[wykład.pdf]] i [[wykład.pdf#page=2]]\n");
    assert_eq!(
        f.host.save_attachment("wykład.pdf", b"%PDF-1.4\n"),
        "assets/wykład.pdf"
    );
    f.host.set_pdf_viewable(true);
    f.page.open_pdf(1, "assets/wykład.pdf", 3, false);
    let route = last_route(&f);
    assert_eq!(route_str(&route, "view"), "page");
    assert_eq!(route_str(&route, "path"), "assets/wykład.pdf");
    assert_eq!(int(&route, "pdfPage"), 3);
    assert_eq!(route_str(&route, "from"), PAGE);
    assert_eq!(int(&route, "fromLine"), 1);
    f.page.open_pdf(1, "assets/wykład.pdf", 1, false);
    assert!(!last_route(&f).contains_key("pdfPage"));
    // A link to a PDF: the viewer at the fragment's page, no heading.
    assert_eq!(
        f.page
            .activate_link(1, "page:wyk%C5%82ad.pdf#page=2", false),
        LinkAction::None
    );
    let route = last_route(&f);
    assert_eq!(route_str(&route, "path"), "assets/wykład.pdf");
    assert_eq!(int(&route, "pdfPage"), 2);
    assert!(!route.contains_key("heading"));
    assert_eq!(route_str(&route, "from"), PAGE);
    f.page
        .activate_link(1, "page:wyk%C5%82ad.pdf#height=400", false);
    assert!(!last_route(&f).contains_key("pdfPage"));
    assert!(f.host.opened_in_other_app().is_empty());
    // Where PDFs cannot be shown (the browser): another app / a new tab, the route unchanged.
    f.host.set_pdf_viewable(false);
    let before = last_route(&f);
    f.page.open_pdf(1, "assets/wykład.pdf", 3, false);
    f.page
        .activate_link(1, "page:wyk%C5%82ad.pdf#page=2", false);
    assert_eq!(
        f.host.opened_in_other_app(),
        vec!["assets/wykład.pdf", "assets/wykład.pdf"]
    );
    assert_eq!(last_route(&f), before);
    f.page.open_pdf(1, "", 1, false); // nothing
    assert_eq!(f.host.opened_in_other_app().len(), 2);
}

#[test]
fn moment_of_an_embedded_sound() {
    // A transcript's moment link under its recording (docs/UI.md "Voice notes"): the embed on the
    // page plays from there — no route; a sound not embedded here, a video, a link without a time
    // and one in a new pane open the player view as before.
    let mut f = Fixture::new(
        "- ![[Nagranie żółwia.m4a]]\n\t- [[Nagranie żółwia.m4a#t=83|1:23]] Dzień dobry.\n\
         - ![](assets/Wyk%C5%82ad%201.mp3)\n- ![[film.mp4]] [[film.mp4#t=5]] [[inne.mp3#t=5]]\n",
    );
    for (name, bytes) in [
        ("Nagranie żółwia.m4a", &b"RIFF"[..]),
        ("Wykład 1.mp3", b"ID3"),
        ("film.mp4", b"mp4"),
        ("inne.mp3", b"ID3"),
    ] {
        assert_eq!(
            f.host.save_attachment(name, bytes),
            format!("assets/{name}")
        );
    }
    let before = last_route(&f);
    let recording = "page:Nagranie%20%C5%BC%C3%B3%C5%82wia.m4a";
    assert_eq!(
        f.page
            .activate_link(1, &format!("{recording}#t%3D83"), false),
        LinkAction::PlayMedia {
            path: "assets/Nagranie żółwia.m4a".into(),
            start: 83000.0
        }
    );
    assert_eq!(last_route(&f), before);
    // A Markdown link to a sound embedded with a Markdown embed.
    match f
        .page
        .activate_link(2, "page:assets%2FWyk%C5%82ad%201.mp3#t%3D1%3A02", false)
    {
        LinkAction::PlayMedia { start, .. } => assert_eq!(start, 62000.0),
        other => panic!("{other:?}"),
    }
    // A video: the player view.
    assert_eq!(
        f.page.activate_link(3, "page:film.mp4#t%3D5", false),
        LinkAction::None
    );
    assert_eq!(route_str(&last_route(&f), "path"), "assets/film.mp4");
    assert_eq!(int(&last_route(&f), "mediaStart"), 5000);
    // Not embedded on this page: the player view.
    assert_eq!(
        f.page.activate_link(3, "page:inne.mp3#t%3D5", false),
        LinkAction::None
    );
    assert_eq!(route_str(&last_route(&f), "path"), "assets/inne.mp3");
    // Without a time, or in a new pane: the player view.
    assert_eq!(f.page.activate_link(1, recording, false), LinkAction::None);
    assert_eq!(
        route_str(&last_route(&f), "path"),
        "assets/Nagranie żółwia.m4a"
    );
    assert_eq!(
        f.page
            .activate_link(1, &format!("{recording}#t%3D83"), true),
        LinkAction::None
    );
    assert_eq!(int(&last_route(&f), "mediaStart"), 83000);
}

#[test]
fn media_embeds() {
    // (What `moment_of_an_embedded_sound` reads: the embeds of sounds and videos with their
    // moments.)
    let f = Fixture::new(
        "- ![[Nagranie żółwia.m4a#t=83]]\n- ![](assets/Wyk%C5%82ad%201.mp3)\n- ![[film.mp4#t=5,10]] ![[inne.mp3]]\n",
    );
    assert_eq!(
        f.host.save_attachment("Nagranie żółwia.m4a", b"RIFF"),
        "assets/Nagranie żółwia.m4a"
    );
    assert_eq!(
        f.host.save_attachment("Wykład 1.mp3", b"ID3"),
        "assets/Wykład 1.mp3"
    );
    assert_eq!(
        f.host.save_attachment("film.mp4", b"mp4"),
        "assets/film.mp4"
    );
    let mut f = f;
    f.page.blocks_mut().invalidate_rendering();
    let sound = f.embed(0, 0);
    assert!(bo(&sound, "media"));
    assert_eq!(st(&sound, "kind"), "audio");
    assert_eq!(dbl(&sound, "start"), 83000.0);
    assert_eq!(dbl(&sound, "end"), -1.0);
    assert_eq!(st(&sound, "path"), "assets/Nagranie żółwia.m4a");
    assert_eq!(st(&sound, "name"), "Nagranie żółwia.m4a");
    let lecture = f.embed(1, 0);
    assert!(bo(&lecture, "media"));
    assert_eq!(st(&lecture, "path"), "assets/Wykład 1.mp3");
    assert_eq!(dbl(&lecture, "start"), -1.0);
    let film = f.embed(2, 0);
    assert_eq!(st(&film, "kind"), "video");
    assert_eq!((dbl(&film, "start"), dbl(&film, "end")), (5000.0, 10000.0));
    // Not in the notebook: in the attachments folder by its name.
    let other = f.embed(2, 1);
    assert_eq!(st(&other, "path"), "assets/inne.mp3");
    f.changed_rows();
}

// --- Drawings ----------------------------------------------------------------------------------

#[test]
fn drawing_file_names() {
    assert_eq!(
        PageController::drawing_file_name_on("Wykład 3", 4),
        "Wykład 3 p. 4"
    );
    assert_eq!(
        PageController::drawing_file_name_on("Plan mieszkania", 0),
        "Plan mieszkania (drawing)"
    );
    assert_eq!(
        PageController::drawing_file_name_on("100%1", 2),
        "100%1 p. 2"
    );
    // (The Polish translation's half: the crate gives the English source text.)
}

#[test]
fn image_slash_command() {
    let mut f = Fixture::new("- Zdjęcie /obr\n");
    let r = f.page.apply_slash_command(0, 9, 13, "image");
    assert_eq!(r.action, "image");
    assert_eq!(f.text(), "- Zdjęcie \n");
    assert_eq!(r.cursor, 9); // (UTF-16: 8)
    assert!(!f.page.image_name_filters().is_empty());
    // The file dialog offers the pictures the editor embeds as pictures: .ico too.
    let filter = &f.page.image_name_filters()[0];
    for ext in ["png", "jpg", "jpeg", "webp", "svg", "avif", "ico"] {
        assert!(
            filter.contains(&format!("*.{ext} ")) || filter.contains(&format!("*.{ext})")),
            "{filter}"
        );
    }
    assert_eq!(f.page.image_name_filters()[1], "All files (*)");
    assert!(!f.page.pick_image_in_browser(0, 0, 0)); // a file dialog outside the browser
}

#[test]
fn drawing_slash_command() {
    // "/drawing": an empty drawing stored as an attachment, embedded where the command was, and
    // the drawing editor opened on it (route "drawing").
    let mut f = Fixture::new("- Wykład z łączności /rys\n");
    let r = f.page.apply_slash_command(0, 23, 27, "drawing");
    assert_eq!(r.action, "drawing");
    assert_eq!(f.text(), "- Wykład z łączności \n");
    let cursor = r.cursor;
    assert_eq!(cursor, 23); // (UTF-16: 19)
    let r = f.page.insert_drawing(0, cursor, cursor);
    assert_eq!(r.path, "assets/Drawing 2026-10-15 10.00.svg");
    assert_eq!(
        f.text(),
        "- Wykład z łączności ![[Drawing 2026-10-15 10.00.svg]]\n"
    );
    assert_eq!(r.caret.row, 0);
    // The file: a picture (its size on the root) carrying an empty scene.
    let svg = f.host.asset(&r.path).unwrap();
    assert!(String::from_utf8_lossy(&svg).contains("width=\"320\" height=\"180\""));
    let d = read_drawing(&svg).unwrap();
    assert!(d.strokes.is_empty());
    // Its embed is a drawing at that path.
    let embed = f.embed(0, 0);
    assert!(bo(&embed, "image"));
    assert!(bo(&embed, "drawing"));
    assert_eq!(st(&embed, "path"), r.path);
    assert_eq!(int(&embed, "width"), 320);
    // A second one in the same minute gets a free name.
    let second = f.page.insert_drawing(0, -1, -1);
    assert_eq!(second.path, "assets/Drawing 2026-10-15 10.00 2.svg");
    // Opening it saves the page first, then asks for the drawing route — with the page it was
    // opened from.
    f.page.open_drawing(&r.path);
    assert_eq!(f.host.file(PAGE), f.text());
    let mut expected = ValueMap::new();
    expected.insert("view".into(), Value::String("drawing".into()));
    expected.insert("path".into(), Value::String(r.path.clone()));
    expected.insert("from".into(), Value::String(PAGE.into()));
    assert_eq!(last_route(&f), expected);
    // Undo takes the embed away (the file stays, as with pictures).
    f.page.undo();
    f.page.undo();
    assert_eq!(f.text(), "- Wykład z łączności \n");
    assert!(f.host.asset(&r.path).is_some());
    // Reading mode: the drawing as a picture.
    f.page.set_read_only(true);
    f.page.open_drawing(&r.path);
    assert_eq!(route_str(&last_route(&f), "view"), "page");
    assert_eq!(f.page.insert_drawing(0, -1, -1).caret.reason, "readingMode");
}

#[test]
fn drawing_on_slash_command() {
    // "/drawing on…": the picker of a picture or a PDF (the view's).
    let mut f = Fixture::new("- Notatki z wykładu /slaj\n");
    // (applySlashCommand(0, 18, 23, "drawingOn").)
    let cursor = f.page.replace_range(0, 19, 24, "");
    assert_eq!(f.text(), "- Notatki z wykładu \n");
    assert_eq!(cursor, 19); // (UTF-16: 18)
    // Found by its Polish and English words.
    for word in ["slajd", "pdf", "podkład", "wykład", "annotate"] {
        assert!(
            filter_slash_commands::<&str>(word, &[])
                .iter()
                .any(|c| c.id == "drawingOn"),
            "{word}"
        );
    }
}

#[test]
fn insert_drawings_on_pdf_pages() {
    // Three pages of a lecture's PDF: three drawings, the first at the caret, each further one a
    // block of its own after it, in order — one undo step.
    let mut f = Fixture::new("- Wykład 3: \n- dalej\n");
    let pdf = "assets/wykład.pdf";
    let items = [
        prepared_backdrop(pdf, 1, "wykład"),
        prepared_backdrop(pdf, 2, "wykład"),
        prepared_backdrop(pdf, 3, "wykład"),
    ];
    let r = f.page.insert_drawings_on(0, 11, 11, &items);
    assert_eq!(
        r.paths,
        vec![
            "assets/wykład p. 1.svg",
            "assets/wykład p. 2.svg",
            "assets/wykład p. 3.svg"
        ]
    );
    assert_eq!(
        f.text(),
        "- Wykład 3: ![[wykład p. 1.svg]]\n- ![[wykład p. 2.svg]]\n- ![[wykład p. 3.svg]]\n- dalej\n"
    );
    // Each a drawing with the page as its backdrop, as the app shows it ("Like the app").
    for (i, path) in r.paths.iter().enumerate() {
        let svg = f.host.asset(path).unwrap();
        let d = read_drawing(&svg).unwrap();
        assert_eq!(d.theme, PaperTheme::Auto);
        let source = backdrop_source(&d).unwrap();
        assert_eq!(source.path, pdf);
        assert_eq!(source.page, i as i32 + 1);
        assert!(String::from_utf8_lossy(&svg).contains("width=\"1232\" height=\"707\"")); // 1200 × 675 and the margin
        assert!(bo(&f.embed(i, 0), "drawing"));
    }
    // One undo step takes the three embeds (the files stay).
    f.page.undo();
    assert_eq!(f.text(), "- Wykład 3: \n- dalej\n");
    assert!(f.host.asset(&r.paths[2]).is_some());
    // The same pages again: free names.
    let again = f
        .page
        .insert_drawings_on(1, -1, -1, &[prepared_backdrop(pdf, 1, "wykład")]);
    assert_eq!(again.paths, vec!["assets/wykład p. 1 2.svg"]);
}

#[test]
fn insert_drawing_on_picture() {
    // A picture (an exported slide, a photo of the board): one drawing, light.
    let mut f = Fixture::new("- Tablica \n");
    f.failed();
    let r = f.page.insert_drawings_on(
        0,
        8,
        8,
        &[prepared("assets/slajd.png", 0, "slajd", 80, 120)],
    );
    assert_eq!(r.paths, vec!["assets/slajd (drawing).svg"]);
    assert_eq!(f.text(), "- Tablica ![[slajd (drawing).svg]]\n");
    let d = read_drawing(&f.host.asset("assets/slajd (drawing).svg").unwrap()).unwrap();
    assert_eq!(d.theme, PaperTheme::Light);
    let b = d.strokes[0].r#box;
    assert_eq!((b.x, b.y, b.w, b.h), (0.0, 0.0, 800.0, 1200.0)); // portrait: 1200 high
    assert_eq!(backdrop_source(&d).unwrap().page, 0);
    // Opening it: the drawing route.
    f.page.open_drawing(&r.paths[0]);
    assert_eq!(route_str(&last_route(&f), "view"), "drawing");
    // A name taken: " 2".
    let second = f.page.insert_drawings_on(
        0,
        -1,
        -1,
        &[prepared_backdrop("assets/slajd.png", 0, "slajd")],
    );
    assert_eq!(second.paths, vec!["assets/slajd (drawing) 2.svg"]);
    assert!(f.failed().is_empty());
    // Items that cannot be used: refused one by one, nothing inserted for them.
    let mut broken = prepared_backdrop("assets/x.png", 0, "x");
    broken.mime_type = "text/html".into();
    let mut failed_item = prepared_backdrop("assets/y.heic", 0, "y");
    failed_item.error = "format".into();
    let before = f.text();
    let none = f.page.insert_drawings_on(
        0,
        -1,
        -1,
        &[broken, failed_item, PreparedBackdrop::default()],
    );
    assert_eq!(none.caret.row, -1);
    assert!(none.paths.is_empty());
    assert_eq!(f.text(), before);
    assert_eq!(
        f.failed(),
        vec![
            "x (drawing).svg",
            "y (drawing).svg",
            "Drawing (drawing).svg"
        ]
    );
}

#[test]
fn insert_drawings_on_odd_names() {
    // The PDF's own name goes into the drawing's name as it is — also with Qt's place markers.
    let rows = [
        (
            "a marker in the name",
            "Stopy 5%1",
            3,
            "assets/Stopy 5%1 p. 3.svg",
        ),
        (
            "the page's marker in the name",
            "Raport %2 – zysk",
            12,
            "assets/Raport %2 – zysk p. 12.svg",
        ),
        (
            "both",
            "%1%2 ćwiczenia",
            1,
            "assets/%1%2 ćwiczenia p. 1.svg",
        ),
        (
            "a picture",
            "Wzrost 50%1",
            0,
            "assets/Wzrost 50%1 (drawing).svg",
        ),
    ];
    for (row, name, page, expected) in rows {
        let mut f = Fixture::new("- \n");
        let path = format!("assets/{name}{}", if page > 0 { ".pdf" } else { ".png" });
        let r = f
            .page
            .insert_drawings_on(0, 2, 2, &[prepared_backdrop(&path, page, name)]);
        assert_eq!(r.paths, vec![expected], "{row}");
    }
}

#[test]
fn insert_drawings_on_prepared_files() {
    // The backdrop job made the drawings' files on its thread (`svg`): stored as they are.
    let mut f = Fixture::new("- Wykład 4: \n");
    f.failed();
    let mut items = Vec::new();
    let mut files = Vec::new();
    for page in 1..=2 {
        let mut item = prepared_backdrop("assets/wykład 4.pdf", page, "wykład 4");
        let d = new_drawing_on_backdrop(
            &BackdropImage {
                bytes: item.bytes.clone(),
                mime_type: "image/png".into(),
                width: 240,
                height: 135,
            },
            &BackdropSource {
                path: "assets/wykład 4.pdf".into(),
                page,
            },
            &random_edit_stamp(1_761_700_000_000),
        )
        .unwrap();
        files.push(to_svg(&d, &Default::default()));
        item.bytes.clear(); // (the job drops the raster: it is inside the file)
        item.svg = files.last().unwrap().clone();
        items.push(item);
    }
    // A failed page of the same job: refused, the others still come.
    let mut bad = prepared_backdrop("assets/wykład 4.pdf", 3, "wykład 4");
    bad.svg = files[0].clone();
    bad.error = "pdf".into();
    items.push(bad);
    let r = f.page.insert_drawings_on(0, 11, 11, &items);
    assert_eq!(
        r.paths,
        vec!["assets/wykład 4 p. 1.svg", "assets/wykład 4 p. 2.svg"]
    );
    assert_eq!(f.failed().len(), 1);
    for (i, path) in r.paths.iter().enumerate() {
        assert_eq!(f.host.asset(path).unwrap(), files[i]);
    }
    assert_eq!(
        f.text(),
        "- Wykład 4: ![[wykład 4 p. 1.svg]]\n- ![[wykład 4 p. 2.svg]]\n"
    );
}

#[test]
fn discard_backdrop_source() {
    // An abandoned pick: the host removes the copy it stored for it.
    let f = Fixture::new("- \n");
    f.page.discard_backdrop_source("assets/Wykład 5 – fale.pdf");
    f.page.discard_backdrop_source("");
    assert_eq!(
        f.host.discarded_imports(),
        vec!["assets/Wykład 5 – fale.pdf"]
    );
}

#[test]
fn import_backdrop_source() {
    // A picked file goes through the host's import (the fake: stored like any).
    let mut f = Fixture::new("- \n");
    let file = format!("{DIR}/Fizyka – wykład 3.pdf");
    f.host.set_local_file(&file, b"%PDF-1.7");
    assert_eq!(
        f.page.import_backdrop_source(&local_file_url(&file)),
        "assets/Fizyka – wykład 3.pdf"
    );
    f.failed();
    assert_eq!(
        f.page
            .import_backdrop_source(&local_file_url(&format!("{DIR}/nie ma.pdf"))),
        ""
    );
    assert_eq!(f.failed(), vec!["nie ma.pdf"]);
    assert_eq!(
        f.page.import_backdrop_source("https://example.org/a.pdf"),
        ""
    );
    assert!(f.failed().is_empty());
}

#[test]
fn insert_recording() {
    // (Rust: insertRecording has no C++ test of its own.) A voice note moved into the notebook,
    // embedded at the caret, the recorder's copy removed.
    let mut f = Fixture::new("- Notatka głosowa: \n- dalej\n");
    let file = format!("{DIR}/Recording 2026-10-15 10.00.m4a");
    f.host.set_local_file(&file, b"RIFF");
    let r = f.page.insert_recording(0, -1, -1, &file);
    assert_eq!(r.path, "assets/Recording 2026-10-15 10.00.m4a");
    assert_eq!(r.target, "Recording 2026-10-15 10.00.m4a");
    assert_eq!(r.caret.row, 0);
    assert_eq!(r.line, 0);
    assert_eq!(
        f.edit(0),
        "Notatka głosowa: ![[Recording 2026-10-15 10.00.m4a]]"
    );
    assert!(f.host.local_file(&file).is_none());
    // Gone: refused.
    f.failed();
    let r = f.page.insert_recording(1, -1, -1, &file);
    assert_eq!(r.caret.row, -1);
    assert_eq!(f.failed(), vec!["Recording 2026-10-15 10.00.m4a"]);
}

#[test]
fn drawing_embeds_follow_their_file() {
    // A plain SVG is a picture; an SVG with an embedded scene is a drawing. A drawing saved again
    // has its embed computed again (its size here).
    let host = Rc::new(FakeEditorHost::new());
    host.set_text_asset(
        "assets/logo.svg",
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\"/>",
    );
    let mut d = Drawing::default();
    host.set_text_asset(
        "assets/szkic ćwiczeń.svg",
        &String::from_utf8(to_svg(&d, &Default::default())).unwrap(),
    );
    host.set_file(PAGE, "- ![[logo.svg]] ![[szkic ćwiczeń.svg]]\n");
    let mut f = fixture_on(host.clone(), PAGE);
    assert_eq!(f.embeds(0).len(), 2);
    assert!(!bo(&f.embed(0, 0), "drawing"));
    assert!(bo(&f.embed(0, 1), "drawing"));
    assert_eq!(int(&f.embed(0, 1), "width"), 320);
    let s = Element {
        id: "a".into(),
        points: vec![
            StrokePoint {
                x: 0.0,
                y: 0.0,
                pressure: 0.5,
            },
            StrokePoint {
                x: 500.0,
                y: 200.0,
                pressure: 0.5,
            },
        ],
        ..Element::default()
    };
    d.strokes = vec![s];
    let bigger = to_svg(&d, &Default::default());
    // The file rewritten in place, reported as a file change.
    host.set_text_asset(
        "assets/szkic ćwiczeń.svg",
        &String::from_utf8(bigger).unwrap(),
    );
    f.changed_count();
    f.page
        .handle_host_event(&HostEvent::FileChanged("assets/szkic ćwiczeń.svg".into()));
    assert_eq!(f.changed_count(), 1);
    assert!(int(&f.embed(0, 1), "width") > 500);
    // Another attachment changing leaves the row alone.
    f.page
        .handle_host_event(&HostEvent::FileChanged("assets/inne.png".into()));
    assert_eq!(f.changed_count(), 0);
}
