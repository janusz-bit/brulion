//! DOCX and the paper HTML (`tst_io_docx.cpp`, and the rows of `tst_io_paper.cpp` that read the
//! paper HTML or the DOCX part by part): PNG and JPEG embedded as they are, their size read from
//! their headers, a JPEG's EXIF orientation turning the drawing (DrawingML's `rot` / `flipH`);
//! anything else, and a picture that cannot be read, shown as "Picture: …" with a warning; a
//! picture larger than the page fitted to it — and, with the stub preparer of this file (the
//! `QImage` one is the paper library's), the paper look of the document.
//!
//! Not here: what reads the paper document laid out (`PaperDocument`'s `QTextDocument`: the PDF's
//! and the printing's) — `paper.rs` lists those rows —, the PDF, and `docxThroughLibreOffice` (it
//! needs the `soffice` program and is skipped without it).

mod common;

use std::collections::HashMap;
use std::rc::Rc;

use brulion_io::exportdocx::DocxExporter;
use brulion_io::exporter::{ExportInput, ExportResult, run_export};
use brulion_io::paperhtml::{
    CHECKED_MARK, MAX_TABLE_CELLS, MAX_TABLE_ROWS, PaperHtml, UNCHECKED_MARK,
};
use brulion_io::paperpicture::{PicturePreparer, PreparedPicture};
use brulion_io::papersize::{
    PaperSize, paper_size_for_locale, paper_size_from_id, paper_size_id, paper_text_area,
};
use brulion_io::picturefile::read_picture_file_info;
use brulion_io::{FileEntry, ZipReadOptions, read_zip};
use brulion_qxml::{ReadElementText, Reader, TokenType};
use jiff::civil::date;

fn be32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn be16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_be_bytes());
}

/// A PNG's signature and IHDR (and an IEND): what the size is read from.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    be32(&mut out, 13);
    out.extend_from_slice(b"IHDR");
    be32(&mut out, width);
    be32(&mut out, height);
    out.extend_from_slice(b"\x08\x06\x00\x00\x00"); // 8 bits, RGBA
    be32(&mut out, 0); // (the CRC: not checked)
    be32(&mut out, 0);
    out.extend_from_slice(b"IEND");
    be32(&mut out, 0xae42_6082);
    out
}

/// A JPEG's markers: an APP1 Exif with the Orientation tag (0: none), a baseline SOF0 of `width` ×
/// `height`, the end.
fn jpeg(width: u16, height: u16, orientation: u16) -> Vec<u8> {
    let mut out = b"\xff\xd8".to_vec();
    if orientation != 0 {
        let mut exif = b"Exif\0\0".to_vec();
        exif.extend_from_slice(b"MM");
        be16(&mut exif, 42);
        be32(&mut exif, 8); // IFD0 right after the TIFF header
        be16(&mut exif, 1);
        be16(&mut exif, 0x0112); // Orientation, SHORT, one
        be16(&mut exif, 3);
        be32(&mut exif, 1);
        be16(&mut exif, orientation);
        be16(&mut exif, 0);
        be32(&mut exif, 0); // no next IFD
        out.extend_from_slice(b"\xff\xe1");
        be16(
            &mut out,
            u16::try_from(exif.len() + 2).expect("a short segment"),
        );
        out.extend_from_slice(&exif);
    }
    out.extend_from_slice(b"\xff\xc0");
    be16(&mut out, 17);
    out.push(8);
    be16(&mut out, height);
    be16(&mut out, width);
    out.extend_from_slice(b"\x03\x01\x22\x00\x02\x11\x01\x03\x11\x01");
    out.extend_from_slice(b"\xff\xd9");
    out
}

fn text(path: &str, content: &str) -> FileEntry {
    FileEntry::new(path, content.as_bytes().to_vec())
}

fn bytes(path: &str, data: &[u8]) -> FileEntry {
    FileEntry::new(path, data.to_vec())
}

/// The preparer the paper library has, as far as these tests need it: a picture of a known format
/// as it is, an SVG as a PNG of a fixed size (the rasterizer is the library's).
fn stub_preparer() -> PicturePreparer {
    Rc::new(|data: &[u8], mime: &str| {
        if mime == "image/svg+xml" {
            return Some(PreparedPicture {
                data: png(480, 240),
                format: "png".to_owned(),
                size: (240.0, 120.0),
            });
        }
        let info = read_picture_file_info(data)?;
        Some(PreparedPicture {
            data: data.to_vec(),
            format: info.format.to_owned(),
            size: (info.pixels.0 as f64, info.pixels.1 as f64),
        })
    })
}

fn export_docx(input: &ExportInput, prepare: Option<PicturePreparer>) -> ExportResult {
    let exporter = DocxExporter { prepare };
    let r = run_export(&exporter, input);
    assert_eq!(r.files.len(), 1);
    r
}

fn parts_of(r: &ExportResult) -> HashMap<String, Vec<u8>> {
    let mut warnings = Vec::new();
    read_zip(&r.files[0].data, &mut warnings, &ZipReadOptions::default())
        .into_iter()
        .map(|e| (e.path, e.data))
        .collect()
}

/// The DOCX of a note showing `picture` (its file named `name`).
fn docx_of(name: &str, picture: &[u8]) -> (HashMap<String, Vec<u8>>, Vec<String>) {
    let input = ExportInput {
        files: vec![
            text("Zdjęcia.md", &format!("Przed ![[{name}]] po\n")),
            bytes(name, picture),
        ],
        vault_name: "Notatki".to_owned(),
        now: Some(date(2026, 12, 1).at(9, 0, 0, 0)),
        ..ExportInput::default()
    };
    let r = export_docx(&input, None);
    (parts_of(&r), r.warnings)
}

const EMU: i64 = 9525; // a CSS px

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    common::find(haystack, needle, 0).is_some()
}

fn extent(tag: &str, cx: i64, cy: i64) -> Vec<u8> {
    format!("<{tag} cx=\"{cx}\" cy=\"{cy}\"/>").into_bytes()
}

fn show(document: &[u8]) -> String {
    String::from_utf8_lossy(document).into_owned()
}

#[test]
fn png_as_it_is() {
    let picture = png(40, 20);
    let (parts, _) = docx_of("płytka.png", &picture);
    assert_eq!(parts["word/media/image1.png"], picture);
    let document = &parts["word/document.xml"];
    assert!(
        contains(document, &extent("wp:extent", 40 * EMU, 20 * EMU)),
        "{}",
        show(document)
    );
    assert!(!contains(document, b" rot=\""));
    assert!(!contains(document, b"flipH"));
}

#[test]
fn jpeg_turned_by_exif() {
    // (orientation, xfrm, shown sideways: 20 × 40, its pixels 40 × 20)
    let rows: [(&str, u16, &str, bool); 9] = [
        ("upright", 1, "<a:xfrm>", false),
        ("no tag", 0, "<a:xfrm>", false),
        ("mirrored", 2, "<a:xfrm flipH=\"1\">", false),
        ("upside down", 3, "<a:xfrm rot=\"10800000\">", false),
        (
            "upside down, mirrored",
            4,
            "<a:xfrm rot=\"10800000\" flipH=\"1\">",
            false,
        ),
        (
            "transposed",
            5,
            "<a:xfrm rot=\"16200000\" flipH=\"1\">",
            true,
        ),
        ("a quarter clockwise", 6, "<a:xfrm rot=\"5400000\">", true),
        (
            "transversed",
            7,
            "<a:xfrm rot=\"5400000\" flipH=\"1\">",
            true,
        ),
        (
            "a quarter anticlockwise",
            8,
            "<a:xfrm rot=\"16200000\">",
            true,
        ),
    ];
    for (row, orientation, xfrm, sideways) in rows {
        let picture = jpeg(40, 20, orientation);
        let (parts, _) = docx_of("zdjęcie.jpg", &picture);
        assert_eq!(parts["word/media/image1.jpeg"], picture, "{row}"); // its own bytes, never re-encoded
        let document = &parts["word/document.xml"];
        assert!(
            contains(document, xfrm.as_bytes()),
            "{row}: {}",
            show(document)
        );
        // Both extents are its pixels' (ECMA-376: the shape before `rot`); turned sideways, the
        // effect extent gives the line the turned picture's room (Word's way: 10 px less on the
        // left and right, 10 px more above and below).
        assert!(
            contains(document, &extent("wp:extent", 40 * EMU, 20 * EMU)),
            "{row}: {}",
            show(document)
        );
        assert!(
            contains(document, &extent("a:ext", 40 * EMU, 20 * EMU)),
            "{row}"
        );
        let side = if sideways { -10 * EMU } else { 0 };
        let vertical = if sideways { 10 * EMU } else { 0 };
        let effect = format!(
            "<wp:effectExtent l=\"{side}\" t=\"{vertical}\" r=\"{side}\" b=\"{vertical}\"/>"
        );
        assert_eq!(
            contains(document, effect.as_bytes()),
            sideways,
            "{row}: {}",
            show(document)
        );
    }
}

#[test]
fn jpeg_headers_of_other_shapes() {
    // Hand-made headers as cameras and editors write them: what is read of each.
    let sof: &[u8] =
        b"\xff\xc0\x00\x11\x08\x00\x14\x00\x28\x03\x01\x22\x00\x02\x11\x01\x03\x11\x01";
    assert_eq!(sof.len(), 19);
    // Intel byte order (II): Orientation 6 little-endian.
    let intel: &[u8] = b"\xff\xd8\xff\xe1\x00\x22Exif\0\0II\x2a\x00\x08\x00\x00\x00\x01\x00\x12\x01\x03\x00\x01\x00\x00\x00\x06\x00\x00\x00\x00\x00\x00\x00";
    assert_eq!(intel.len(), 38);
    let dht: &[u8] = b"\xff\xc4\x00\x04\x00\x00\xff\xff";
    let cut: &[u8] = b"\xff\xd8\xff\xe1\x00\x0cExif\0\0MM\x00\x2a";
    assert_eq!(cut.len(), 16);
    let end: &[u8] = b"\xff\xd9";
    let rows: [(&str, Vec<u8>, &str); 4] = [
        (
            "intel order",
            [intel, sof, end].concat(),
            "<a:xfrm rot=\"5400000\">",
        ),
        // An orientation that is none of the eight: upright.
        ("orientation 9", jpeg(40, 20, 9), "<a:xfrm>"),
        // A table (DHT) and fill bytes before the frame.
        (
            "a table and fill first",
            [b"\xff\xd8".as_slice(), dht, sof, end].concat(),
            "<a:xfrm>",
        ),
        // An Exif cut short: no orientation, the frame still read.
        ("exif cut short", [cut, sof, end].concat(), "<a:xfrm>"),
    ];
    for (row, data, xfrm) in rows {
        let (parts, _) = docx_of("zdjęcie.jpg", &data);
        assert_eq!(parts["word/media/image1.jpeg"], data, "{row}");
        let document = &parts["word/document.xml"];
        assert!(
            contains(document, xfrm.as_bytes()),
            "{row}: {}",
            show(document)
        );
    }
}

#[test]
fn others_are_labels() {
    let rows: [(&str, &str, Vec<u8>); 5] = [
        ("gif", "ruch.gif", b"GIF89a\x02\x00\x02\x00".to_vec()),
        (
            "svg",
            "plan.svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec(),
        ),
        ("a cut png", "zepsuty.png", png(40, 20)[..20].to_vec()),
        ("a png of no size", "pusty.png", png(0, 20)),
        (
            "a jpeg without its frame",
            "pół.jpg",
            b"\xff\xd8\xff\xd9".to_vec(),
        ),
    ];
    for (row, name, data) in rows {
        let (parts, warnings) = docx_of(name, &data);
        let document = &parts["word/document.xml"];
        let label = format!("Picture: {name}");
        assert!(
            contains(document, label.as_bytes()),
            "{row}: {}",
            show(document)
        );
        assert!(!contains(document, b"<w:drawing>"), "{row}");
        assert!(!warnings.is_empty(), "{row}");
    }
}

#[test]
fn large_picture_fits_the_page() {
    let picture = png(4000, 2000);
    let (parts, _) = docx_of("panorama.png", &picture);
    assert_eq!(parts["word/media/image1.png"], picture); // (not scaled: there is no preparer)
    let width = paper_text_area(PaperSize::A4).0;
    let document = &parts["word/document.xml"];
    let cx = format!("<wp:extent cx=\"{}", (width.round() as i64) * EMU);
    assert!(contains(document, cx.as_bytes()), "{}", show(document));
}

// --- tst_io_paper.cpp -------------------------------------------------------------------------

#[test]
fn paper_sizes() {
    let rows = [
        ("Polska", "pl_PL", "a4"),
        ("USA", "en_US", "letter"),
        ("Kanada", "fr_CA", "letter"),
        ("Meksyk", "es_MX", "letter"),
        ("Wielka Brytania", "en_GB", "a4"),
        ("Niemcy", "de_DE", "a4"),
        ("C", "C", "a4"),
    ];
    for (row, locale, paper) in rows {
        assert_eq!(paper_size_id(paper_size_for_locale(locale)), paper, "{row}");
        assert_eq!(
            paper_size_from_id(paper),
            paper_size_for_locale(locale),
            "{row}"
        );
    }
}

#[test]
fn paper_ids() {
    assert_eq!(paper_size_from_id("LETTER"), PaperSize::Letter);
    assert_eq!(paper_size_from_id("b5"), PaperSize::A4);
    assert_eq!(paper_size_from_id(""), PaperSize::A4);
    // The text area: 20 mm margins on each side, in CSS px.
    let (w, h) = paper_text_area(PaperSize::A4);
    assert!((w - 170.0 / 25.4 * 96.0).abs() < 1e-9);
    assert!((h - 257.0 / 25.4 * 96.0).abs() < 1e-9);
    let (w, h) = paper_text_area(PaperSize::Letter);
    assert!((w - 175.9 / 25.4 * 96.0).abs() < 1e-9);
    assert!((h - 239.4 / 25.4 * 96.0).abs() < 1e-9);
}

const REMONT: &str = "# Remont łazienki\n\n\
Zażółć gęślą jaźń — **pogrubione**, *kursywa*, ~~skreślone~~, `kod`, ==ważne== i \
[strona](https://example.org/remont).\n\n\
## Zadania\n\n\
- [ ] Kupić płytki 📅 2026-11-20\n\
- [x] Zmierzyć ściany\n\
- Zwykły punkt\n\
\x20 - Podpunkt ąę\n\n\
3. trzeci\n\
4. czwarty\n\n\
| Pomieszczenie | Koszt |\n\
| --- | ---: |\n\
| Łazienka | 1200 zł |\n\
| Kuchnia | 800 zł |\n\n\
```cpp\n\
int żółw = 1;\n\
return żółw;\n\
```\n\n\
> Cytat o ścianach\n\n\
Wzór $x^2 + y_1$ i link do [[Zakupy]].\n\n\
![[assets/płytka.png]]\n\n\
```mermaid\n\
flowchart LR\n\
\x20 A[Zakupy] --> B[Montaż]\n\
```\n";

fn page_input() -> ExportInput {
    ExportInput {
        files: vec![
            text("Projekty/Remont łazienki.md", REMONT),
            text("Zakupy.md", "- mleko\n"),
            bytes("assets/płytka.png", &png(1600, 800)),
        ],
        vault_name: "Remont łazienki".to_owned(),
        now: Some(date(2026, 11, 3).at(10, 30, 0, 0)),
        ..ExportInput::default()
    }
}

/// Only the page of `input` (its attachments too): the page export's input.
fn only_page(mut input: ExportInput) -> ExportInput {
    input.files.retain(|f| f.path != "Zakupy.md");
    input
}

/// The paper HTML of `input` (cleaned like `run_export`) with the stub preparer.
fn paper_of(input: &ExportInput) -> PaperHtml {
    let cleaned = brulion_io::exporter::clean_export_input(input);
    PaperHtml::new(
        &cleaned,
        paper_text_area(PaperSize::A4),
        Some(stub_preparer()),
    )
}

#[test]
fn document_of_one_page() {
    let paper = paper_of(&only_page(page_input()));
    assert_eq!(paper.title(), "Remont łazienki");
    assert_eq!(paper.note_count(), 1);
    let html = paper.html();
    // The title once: no notebook heading, no contents, the repeated "# Remont łazienki" gone.
    assert_eq!(html.matches("Remont łazienki").count(), 1, "{html}");
    assert!(html.contains("<h1 class=\"title\">Remont łazienki</h1>"));
    assert!(!html.contains("Contents"));
    assert!(html.contains("Zażółć gęślą jaźń"));
    // The checkboxes are the items' first characters (the writers make them markers).
    assert_eq!(html.matches(UNCHECKED_MARK).count(), 1);
    assert_eq!(html.matches(CHECKED_MARK).count(), 1);
    assert!(!html.contains("<input"));
    // Dates in words: emoji fonts are colour bitmaps a PDF does not show.
    assert!(html.contains("due: 2026-11-20"), "{html}");
    assert!(!html.contains("📅"));
    // The link to the web stays one; [[Zakupy]] (not in this export) is text, no link into nowhere.
    assert!(html.contains("<a href=\"https://example.org/remont\">strona</a>"));
    assert!(!html.contains("href=\"#"));
    assert!(
        html.contains("<span class=\"missing\">Zakupy</span>"),
        "{html}"
    );
    // Borders on the table; the highlight's colour; <del> as <s>.
    assert!(html.contains("<table border=\"1\" cellspacing=\"0\" cellpadding=\"4\""));
    assert!(html.contains("<span style=\"background-color:#f9e2a6\">ważne</span>"));
    assert!(html.contains("<s>skreślone</s>"));
    assert!(!html.contains("<del>"));
    // The picture (scaled to the text width) and the diagram.
    let text_width = paper.text_width();
    assert_eq!(paper.pictures().len(), 2);
    let photo = paper
        .pictures()
        .values()
        .find(|p| p.data == png(1600, 800))
        .expect("the photo");
    assert_eq!(photo.format, "png");
    assert_eq!(photo.size.0.round(), text_width.round());
    assert_eq!((photo.size.1 * 2.0).round(), text_width.round());
    for p in paper.pictures().values() {
        assert!(p.size.0 <= text_width + 0.5);
    }
    assert!(!html.contains("flowchart LR"));
    assert!(!html.contains("Diagram source"));
    assert!(paper.warnings().is_empty(), "{:?}", paper.warnings());
}

#[test]
fn chips_in_words() {
    let rows = [
        ("due", "- [ ] Płytki 📅 2026-11-20\n", "due: 2026-11-20"),
        (
            "scheduled",
            "- [ ] Płytki ⏳ 2026-11-18\n",
            "scheduled: 2026-11-18",
        ),
        (
            "start",
            "- [ ] Płytki 🛫 2026-11-17\n",
            "starts: 2026-11-17",
        ),
        ("done", "- [x] Płytki ✅ 2026-11-02\n", "done: 2026-11-02"),
        ("priority", "- [ ] Płytki ⏫\n", "priority: high"),
        (
            "recurring task",
            "- [ ] Śmieci 📅 2026-11-04 🔁 every week\n",
            "repeats: every week",
        ),
        (
            "reminder",
            "Zadzwonić ⏰ 2026-11-04 09:00\n",
            "reminder: 2026-11-04 09:00",
        ),
        (
            "alarm",
            "Pobudka ⏰! 2026-11-04 06:30\n",
            "alarm: 2026-11-04 06:30",
        ),
        ("emoji of the text stays", "Kot 🐈 śpi\n", "Kot 🐈 śpi"),
    ];
    for (row, content, words) in rows {
        let input = ExportInput {
            files: vec![text("Daty.md", content)],
            ..ExportInput::default()
        };
        let paper = paper_of(&input);
        assert!(paper.html().contains(words), "{row}: {}", paper.html());
        for emoji in ["📅", "⏳", "🛫", "✅", "⏫", "⏰", "🔁"] {
            assert!(!paper.html().contains(emoji), "{row}: {emoji}");
        }
    }
}

fn docx_parts_of(input: &ExportInput) -> (HashMap<String, Vec<u8>>, ExportResult) {
    let r = export_docx(input, Some(stub_preparer()));
    (parts_of(&r), r)
}

fn document_of(input: &ExportInput) -> Vec<u8> {
    docx_parts_of(input).0["word/document.xml"].clone()
}

#[test]
fn tag_tints_on_paper_in_docx() {
    // Extensions' styles of blocks by tag (brulion.app.tagStyle): the paper documents keep the
    // background — light, the tint over the paper. DOCX has no transparency: the shading is the
    // tint over white, light, never the full colour.
    let mut input = ExportInput {
        files: vec![text(
            "Zadania.md",
            "- Zapłacić czynsz #pilne\n- Zwykły blok\n\nAkapit #pilne\n",
        )],
        ..ExportInput::default()
    };
    input.tag_styles = HashMap::from([(
        "pilne".to_owned(),
        brulion_markdown::TagStyle::new("danger", true, true),
    )]);
    let document = show(&document_of(&input));
    let marker = "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"";
    let at = document.find(marker).expect("a shading");
    let fill = &document[at + marker.len()..at + marker.len() + 6];
    // danger (#b23c31) at 14 % over white — QTextDocument keeps the alpha as 35 / 255 —:
    // 255 − (255 − c) × 35 / 255 for each channel, never the full colour.
    assert_eq!(fill, "F4E4E3", "{document}");
}

#[test]
fn docx_transparent_colours_over_white() {
    // A colour with alpha in Word — which has none — is that colour over the white page: an
    // Obsidian highlight `#FF5582A6` (65 %), never its full pink.
    let input = ExportInput {
        files: vec![text(
            "Zakreślenia.md",
            "Zażółć <mark style=\"background: #FF5582A6;\">gęślą</mark> jaźń\n",
        )],
        ..ExportInput::default()
    };
    let document = show(&document_of(&input));
    assert!(document.contains("w:fill=\"FF90AE\""), "{document}");
    assert!(!document.contains("w:fill=\"FF5582\""));
}

#[test]
fn docx_keeps_the_paper_look() {
    // The paper style sheet's colours and weights, as Word properties.
    let tab_in_code =
        "<w:r><w:rStyle w:val=\"VerbatimChar\"/><w:sz w:val=\"18\"/></w:rPr><w:tab/></w:r>"
            .replace("<w:r><w:rStyle", "<w:r><w:rPr><w:rStyle");
    let rows = [
        (
            "callout box",
            "> [!note] Uwaga\n> Zażółć gęślą jaźń\n",
            "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F6F2E8\"/>".to_owned(),
        ),
        (
            "callout title bold",
            "> [!note] Uwaga\n> treść\n",
            "<w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">Uwaga".to_owned(),
        ),
        (
            "scheduled",
            "- [ ] Malowanie ⏳ 2026-12-01\n",
            "<w:color w:val=\"6A4F93\"/>".to_owned(),
        ),
        (
            "reminder",
            "Zadzwonić ⏰ 2026-11-04 09:00\n",
            "<w:color w:val=\"7A4F00\"/>".to_owned(),
        ),
        (
            "recurrence",
            "- [ ] Śmieci 📅 2026-11-04 🔁 every week\n",
            "<w:color w:val=\"2A6E44\"/>".to_owned(),
        ),
        (
            "link to a note",
            "Zobacz [[Łazienka]]\n",
            "<w:color w:val=\"2C6AA3\"/>".to_owned(),
        ),
        (
            "done task's date",
            "- [x] Kafelki ✅ 2026-11-02\n",
            "<w:color w:val=\"535A6A\"/>".to_owned(),
        ),
        // Line breaks, code's tabs and empty lines, a rule, a formula.
        (
            "line break",
            "Pierwsza  \nDruga\n",
            "<w:t xml:space=\"preserve\">Pierwsza</w:t></w:r><w:r><w:br/></w:r><w:r><w:t xml:space=\"preserve\">Druga</w:t>".to_owned(),
        ),
        // Quotes indented by their depth; runs split exactly where the look changes.
        // Pieces of one look are one run (inline maths' spans inside a sentence's text).
        (
            "maths in its sentence's run",
            "Suma $2+2$ to cztery.\n",
            "<w:p><w:r><w:t xml:space=\"preserve\">Suma 2 + 2 to cztery.</w:t></w:r></w:p>".to_owned(),
        ),
        (
            "quote",
            "> Cytat\n",
            "<w:pStyle w:val=\"Quote\"/><w:ind w:left=\"270\"/>".to_owned(),
        ),
        (
            "highlight",
            "Zażółć ==gęślą== jaźń\n",
            "Zażółć </w:t></w:r><w:r><w:rPr><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F9E2A6\"/></w:rPr><w:t xml:space=\"preserve\">gęślą</w:t></w:r><w:r><w:t xml:space=\"preserve\"> jaźń</w:t>".to_owned(),
        ),
        (
            "bold between plain",
            "Zwykły **gruby** zwykły\n",
            "Zwykły </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">gruby</w:t></w:r><w:r><w:t xml:space=\"preserve\"> zwykły</w:t>".to_owned(),
        ),
        (
            "a heading's runs not bold",
            "treść\n",
            "<w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:t xml:space=\"preserve\">Łazienka</w:t>".to_owned(),
        ),
        (
            "empty item",
            "- jeden\n-\n- trzy\n",
            "jeden</w:t></w:r></w:p><w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr></w:p><w:p>".to_owned(),
        ),
        (
            "nested list",
            "- jeden\n  - dwa\n",
            "<w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr><w:r><w:t xml:space=\"preserve\">jeden</w:t></w:r></w:p><w:p><w:pPr><w:numPr><w:ilvl w:val=\"1\"/>".to_owned(),
        ),
        ("tab in code", "```\n\tżółw();\n```\n", tab_in_code),
        (
            "empty line in code",
            "```\nżółw\n\nkot\n```\n",
            "<w:p><w:pPr><w:pStyle w:val=\"SourceCode\"/></w:pPr></w:p>".to_owned(),
        ),
        (
            "rule",
            "Przed\n\n---\n\nPo\n",
            "<w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"BDB6A6\"/></w:pBdr>".to_owned(),
        ),
        (
            "formula centred",
            "```math\nx^2 + y^2\n```\n",
            "<w:jc w:val=\"center\"/>".to_owned(),
        ),
    ];
    for (row, markdown, shown) in rows {
        let input = ExportInput {
            files: vec![text("Łazienka.md", markdown)],
            ..ExportInput::default()
        };
        let document = show(&document_of(&input));
        assert!(document.contains(&shown), "{row}: {document}");
    }
}

#[test]
fn docx_pictures() {
    // Each picture shown is a file of the package; text after a picture keeps its space.
    let input = ExportInput {
        files: vec![
            text("Płytki.md", "Przed ![[płytka.png]] po\n\n![[płytka.png]]\n"),
            bytes("płytka.png", &png(40, 20)),
        ],
        ..ExportInput::default()
    };
    let (parts, _) = docx_parts_of(&input);
    assert!(parts.contains_key("word/media/image1.png"));
    assert!(parts.contains_key("word/media/image2.png"));
    let document = show(&parts["word/document.xml"]);
    assert_eq!(document.matches("<w:drawing>").count(), 2);
    assert!(
        document.contains("</w:drawing></w:r><w:r><w:t xml:space=\"preserve\"> po</w:t>"),
        "{document}"
    );
}

#[test]
fn docx_code_lines() {
    // A code block's lines are paragraphs of its own, each one once.
    let input = ExportInput {
        files: vec![text("Kod.md", "```\nżółw\nkot\n```\n")],
        ..ExportInput::default()
    };
    let document = show(&document_of(&input));
    assert_eq!(
        document.matches("<w:pStyle w:val=\"SourceCode\"/>").count(),
        2
    );
}

#[test]
fn docx_deep_lists_stop_at_words_last_level() {
    // Ten levels of a list: the paper document's last level (8) holds the deeper ones.
    let mut markdown = String::new();
    for level in 0..10 {
        markdown.push_str(&format!("{}- poziom {level}\n", " ".repeat(level * 2)));
    }
    let input = ExportInput {
        files: vec![text("Lista.md", &markdown)],
        ..ExportInput::default()
    };
    let document = show(&document_of(&input));
    assert!(document.contains("<w:ilvl w:val=\"7\"/>"));
    assert!(!document.contains("<w:ilvl w:val=\"8\"/>"));
}

#[test]
fn docx_notes_start_on_new_pages() {
    let document = show(&document_of(&page_input()));
    assert_eq!(document.matches("<w:pageBreakBefore/>").count(), 1); // the second of two notes
}

#[test]
fn document_of_several_notes() {
    let paper = paper_of(&page_input());
    assert_eq!(paper.note_count(), 2);
    assert_eq!(paper.title(), "Remont łazienki"); // the notebook's name given
    // The second note on its own page.
    assert_eq!(paper.html().matches("page-break-before:always").count(), 1);
    assert!(paper.html().contains("mleko"));
}

#[test]
fn document_loads_only_its_pictures() {
    let rows = [
        (
            "picture from the internet",
            "![kot](https://example.org/kot.png)\n",
            "kot",
        ),
        ("local file", "![passwd](file:///etc/passwd)\n", "passwd"),
        ("app resource", "![ikona](qrc:/icons/x.svg)\n", "ikona"),
        ("missing attachment", "![[nie ma.png]]\n", "nie ma.png"),
        ("raw html", "<img src=\"/etc/hostname\">\n", "<img"),
    ];
    for (row, content, shown) in rows {
        let input = ExportInput {
            files: vec![text("Obrazy.md", content)],
            ..ExportInput::default()
        };
        let paper = paper_of(&input);
        assert!(paper.pictures().is_empty(), "{row}");
        let escaped = shown.replace('<', "&lt;");
        assert!(paper.html().contains(&escaped), "{row}: {}", paper.html());
        // Nothing in the document is a picture (no broken-picture icon either).
        assert!(!paper.html().contains("<img"), "{row}: {}", paper.html());
    }
}

#[test]
fn broken_pictures() {
    let rows: [(&str, Vec<u8>); 4] = [
        ("not a picture", b"\x89PNG-to-nie-jest-obraz".to_vec()),
        ("empty", Vec::new()),
        ("cut png", png(40, 40)[..20].to_vec()),
        (
            "svg error",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect".to_vec(),
        ),
    ];
    for (row, data) in rows {
        let input = ExportInput {
            files: vec![
                text(
                    "Zdjęcia.md",
                    "Przed ![[zepsuty.png]] po\n\n![[zepsuty.svg]]\n",
                ),
                bytes("zepsuty.png", &data),
                bytes("zepsuty.svg", &data),
            ],
            ..ExportInput::default()
        };
        for prepare in [None, Some(stub_preparer())] {
            let r = export_docx(&input, prepare.clone());
            assert!(!r.files[0].data.is_empty(), "{row}");
            if prepare.is_none() {
                assert!(!r.warnings.is_empty(), "{row}"); // the picture could not be shown
            }
        }
        let paper = PaperHtml::new(
            &brulion_io::exporter::clean_export_input(&input),
            paper_text_area(PaperSize::A4),
            None,
        );
        assert!(paper.html().contains("Przed"), "{row}");
        assert!(paper.html().contains(" po"), "{row}");
        assert!(paper.pictures().is_empty(), "{row}");
    }
}

/// Is the XML well-formed?
fn well_formed(xml: &[u8]) -> bool {
    let mut r = Reader::from_bytes(xml);
    while !r.at_end() {
        r.read_next();
    }
    !r.has_error()
}

/// The text of the w:t elements of a WordprocessingML part.
fn word_text(xml: &[u8]) -> String {
    let utf16 = |s: &str| -> Vec<u16> { s.encode_utf16().collect() };
    let (wt, wp) = (utf16("w:t"), utf16("w:p"));
    let mut out = String::new();
    let mut r = Reader::from_bytes(xml);
    while !r.at_end() {
        match r.read_next() {
            TokenType::StartElement if r.qualified_name() == wt.as_slice() => {
                let text = r.read_element_text(ReadElementText::ErrorOnUnexpectedElement);
                out.push_str(&String::from_utf16_lossy(&text));
            }
            TokenType::EndElement if r.qualified_name() == wp.as_slice() => out.push('\n'),
            _ => {}
        }
    }
    out
}

#[test]
fn docx_of_a_page() {
    let (parts, r) = docx_parts_of(&only_page(page_input()));
    let f = &r.files[0];
    assert_eq!(f.name, "Remont łazienki-2026-11-03.docx");
    assert_eq!(
        f.mime,
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    );
    assert!(brulion_io::is_zip(&f.data));
    for part in [
        "[Content_Types].xml",
        "_rels/.rels",
        "word/document.xml",
        "word/styles.xml",
        "word/numbering.xml",
        "word/settings.xml",
        "word/_rels/document.xml.rels",
        "docProps/core.xml",
        "docProps/app.xml",
    ] {
        assert!(parts.contains_key(part), "{part}");
        assert!(well_formed(&parts[part]), "{part}");
    }
    let document = &parts["word/document.xml"];
    let text = word_text(document);
    let xml = show(document);
    assert!(text.contains("Zażółć gęślą jaźń"), "{text}");
    assert_eq!(text.matches("Remont łazienki").count(), 1);
    assert!(text.contains("int żółw = 1;"));
    assert!(text.contains("1200 zł"));
    assert!(!text.contains('☐'));
    // Styles of headings, code, quotes; character styles of code and links.
    for needle in [
        "<w:pStyle w:val=\"Heading1\"/>",
        "<w:pStyle w:val=\"Heading2\"/>",
        "<w:pStyle w:val=\"SourceCode\"/>",
        "<w:rStyle w:val=\"VerbatimChar\"/>",
        "<w:b/>",
        "<w:i/>",
        "<w:strike/>",
        "<w:vertAlign w:val=\"superscript\"/>",
        // Lists: the task's checkboxes, bullets on two levels, numbers from 3.
        "<w:numId w:val=\"2\"/>",
        "<w:numId w:val=\"3\"/>",
        "<w:ilvl w:val=\"1\"/><w:numId w:val=\"1\"/>",
        "<w:numId w:val=\"4\"/>", // the numbered list
        "<w:tbl>",
    ] {
        assert!(xml.contains(needle), "{needle}");
    }
    let numbering = show(&parts["word/numbering.xml"]);
    assert!(numbering.contains("<w:num w:numId=\"4\"><w:abstractNumId w:val=\"1\"/>"));
    assert!(numbering.contains('☐') && numbering.contains('☑'));
    // The table with its header row.
    assert_eq!(xml.matches("<w:tblHeader/>").count(), 1); // the header row only, not the two below it
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!(xml.matches("<w:gridCol ").count(), 2);
    // The link to the web; the page link is text.
    let rels = show(&parts["word/_rels/document.xml.rels"]);
    assert!(rels.contains("Target=\"https://example.org/remont\" TargetMode=\"External\""));
    assert!(xml.contains("<w:hyperlink r:id="));
    assert!(text.contains("Zakupy"));
    // Pictures: the photo (its own PNG) and the diagram.
    assert!(xml.contains("<a:blip r:embed="));
    assert_eq!(parts["word/media/image1.png"], png(1600, 800));
    assert!(parts.contains_key("word/media/image2.png"));
    assert!(show(&parts["[Content_Types].xml"]).contains("Extension=\"png\""));
    let core = show(&parts["docProps/core.xml"]);
    assert!(core.contains("<dc:title>Remont łazienki</dc:title>"));
    // The time of the export, as UTC (a local time: the system's zone reads it).
    let created = date(2026, 11, 3)
        .at(10, 30, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .expect("a time")
        .with_time_zone(jiff::tz::TimeZone::UTC)
        .datetime();
    assert!(
        core.contains(&format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:00Z",
            created.year(),
            created.month(),
            created.day(),
            created.hour(),
            created.minute()
        )),
        "{core}"
    );
    // The page size: A4 by default, Letter when asked.
    assert!(xml.contains("<w:pgSz w:w=\"11906\" w:h=\"16838\"/>"));
    let mut letter = only_page(page_input());
    letter.paper_size = "letter".to_owned();
    assert!(show(&document_of(&letter)).contains("<w:pgSz w:w=\"12240\" w:h=\"15840\"/>"));
}

#[test]
fn docx_escapes_everything() {
    // (The C++'s lone surrogate cannot occur in a Rust string: U+FFFD in its place.)
    let rows = [
        (
            "markup",
            "<w:p>& \"cudzysłów\" </w:body>\n",
            "<w:p>& \"cudzysłów\" </w:body>",
        ),
        ("control characters", "a\u{1}b\u{8}c\u{1F}d\n", "abcd"),
        ("replacement character", "x\u{FFFD}y\n", "x\u{FFFD}y"),
        ("emoji", "Kot 🐈 ąę\n", "Kot 🐈 ąę"),
        (
            "link with quotes",
            "[a](https://example.org/?q=\"x\"&y=1)\n",
            "a",
        ),
    ];
    for (row, content, expected) in rows {
        let input = ExportInput {
            files: vec![text("Wrogi.md", content)],
            ..ExportInput::default()
        };
        let (parts, _) = docx_parts_of(&input);
        for (path, data) in &parts {
            if path.ends_with(".xml") || path.ends_with(".rels") {
                assert!(well_formed(data), "{row}: {path}");
            }
        }
        let words = word_text(&parts["word/document.xml"]);
        assert!(words.contains(expected), "{row}: {words}");
    }
}

#[test]
fn docx_columns_are_capped() {
    let header: Vec<String> = (0..80).map(|c| format!("K{c}")).collect();
    let delimiter: Vec<&str> = vec!["---"; 80];
    let row: Vec<String> = (0..80).map(|c| format!("ż{c}")).collect();
    let input = ExportInput {
        files: vec![text(
            "Szeroka.md",
            &format!(
                "| {} |\n| {} |\n| {} |\n",
                header.join(" | "),
                delimiter.join(" | "),
                row.join(" | ")
            ),
        )],
        ..ExportInput::default()
    };
    let (parts, r) = docx_parts_of(&input);
    let document = &parts["word/document.xml"];
    assert_eq!(
        show(document).matches("<w:gridCol ").count(),
        brulion_io::docx::MAX_DOCX_COLUMNS
    );
    assert!(well_formed(document));
    assert!(!r.warnings.is_empty());
}

#[test]
fn hostile() {
    let mut huge = "| a | b | c | d | e |\n| - | - | - | - | - |\n".to_owned();
    for r in 0..6000 {
        huge.push_str(&format!("| ż{r} | ó | ł | ę | ą |\n"));
    }
    let mut deep = String::new();
    for d in 0..60 {
        deep.push_str(&format!("{}- poziom {d}\n", " ".repeat(d * 2)));
    }
    let mut quotes = String::new();
    for d in 0..40 {
        quotes.push_str(&format!("{} cytat {d}\n\n", ">".repeat(d + 1)));
    }
    let mut tasks = String::new();
    for d in 0..30 {
        tasks.push_str(&format!(
            "{}{}{d}\n",
            " ".repeat(d * 2),
            if d % 2 == 1 {
                "- [x] zrobione "
            } else {
                "- [ ] do zrobienia "
            }
        ));
    }
    let mut diagram = "```mermaid\nflowchart TD\n".to_owned();
    for i in 0..400 {
        diagram.push_str(&format!("  N{i}[Węzeł {i}] --> N{}\n", i + 1));
    }
    diagram.push_str("```\n");
    let rows = [
        ("huge table", huge),
        ("deep list", deep),
        ("deep quotes", quotes),
        ("deep tasks", tasks),
        ("long word", format!("{}\n", "ż".repeat(20000))),
        ("giant diagram", diagram),
        (
            "broken mermaid",
            "```mermaid\nflowchart LR\n  A[nie zamknięte --> B\n```\n".to_owned(),
        ),
        (
            "raw html",
            "<table><tr><td>x</td></tr></table>\n<svg><script>alert(1)</script></svg>\n".to_owned(),
        ),
        ("empty", String::new()),
    ];
    for (row, content) in rows {
        let input = ExportInput {
            files: vec![text("Wroga strona.md", &content)],
            ..ExportInput::default()
        };
        let (parts, r) = docx_parts_of(&input);
        assert_eq!(r.files.len(), 1, "{row}");
        assert!(well_formed(&parts["word/document.xml"]), "{row}");
        assert!(well_formed(&parts["word/numbering.xml"]), "{row}");
    }
}

#[test]
fn huge_table_is_cut() {
    let mut huge = "| a | b |\n| - | - |\n".to_owned();
    for r in 0..30000 {
        huge.push_str(&format!("| {r} | x |\n"));
    }
    let input = ExportInput {
        files: vec![text("Tabela.md", &huge)],
        ..ExportInput::default()
    };
    let paper = paper_of(&input);
    assert_eq!(
        paper.html().matches("<tr>").count() + paper.html().matches("<tr ").count(),
        MAX_TABLE_ROWS
    );
    assert_eq!(paper.warnings().len(), 1);
    // "(28501 more rows are left out)": the header and 30000 rows.
    assert!(
        paper.html().contains(&format!(
            "({} more rows are left out)",
            30001 - MAX_TABLE_ROWS
        )),
        "{}",
        &paper.html()[paper.html().len().saturating_sub(300)..]
    );
    // A wide table keeps fewer rows.
    let mut wide = format!("|{}\n|{}\n", " k |".repeat(50), " - |".repeat(50));
    for _ in 0..1000 {
        wide.push_str(&format!("|{}\n", " ż |".repeat(50)));
    }
    let input = ExportInput {
        files: vec![text("Szeroka.md", &wide)],
        ..ExportInput::default()
    };
    let paper = paper_of(&input);
    assert_eq!(
        paper.html().matches("<tr>").count() + paper.html().matches("<tr ").count(),
        MAX_TABLE_CELLS / 50
    );
}

#[test]
fn deep_lists_are_clamped() {
    // (The C++ reads the `QTextList` indents of the laid-out document; the DOCX of the same list
    // has the last level and every item's text.)
    let mut deep = String::new();
    for d in 0..30 {
        deep.push_str(&format!("{}- poziom {d}\n", " ".repeat(d * 2)));
    }
    let input = ExportInput {
        files: vec![text("Głęboko.md", &deep)],
        ..ExportInput::default()
    };
    let document = document_of(&input);
    let xml = show(&document);
    assert!(xml.contains("<w:ilvl w:val=\"7\"/>"));
    assert!(!xml.contains("<w:ilvl w:val=\"8\"/>"));
    assert!(word_text(&document).contains("poziom 29"));
    // Every level has its own item, in order.
    let words = word_text(&document);
    let mut at = 0;
    for d in 0..30 {
        let found = words[at..].find(&format!("poziom {d}")).expect("the item");
        at += found;
    }
}
