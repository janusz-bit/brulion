use std::collections::BTreeMap;
use std::io::Write;

use super::*;

const WYKLAD: &[u8] = include_bytes!("../../../../../tests/data/pdf/wyklad.pdf");
const SPIS: &[u8] = include_bytes!("../../../../../tests/data/pdf/spis.pdf");

/// A PDF of `objects` (number, body) with a classic cross-reference table; object 1 is its root.
fn pdf(objects: &[(i32, Vec<u8>)]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = BTreeMap::new();
    for (num, body) in objects {
        offsets.insert(*num, out.len());
        out.extend_from_slice(format!("{num} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let size = offsets.keys().max().copied().unwrap_or(0) + 1;
    out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for num in 1..size {
        let row = match offsets.get(&num) {
            Some(offset) => format!("{offset:010} 00000 n \n"),
            None => "0000000000 65535 f \n".to_owned(),
        };
        out.extend_from_slice(row.as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    out
}

fn stream(dictionary: &str, data: &[u8]) -> Vec<u8> {
    let mut out = format!("<< {dictionary} /Length {} >>\nstream\n", data.len()).into_bytes();
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream");
    out
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    packed.write_all(data).unwrap();
    packed.finish().unwrap()
}

/// A TrueType font in WinAnsi whose every glyph is half an em wide.
const MEASURED_FONT: &str = "<< /Type /Font /Subtype /TrueType /BaseFont /Mono \
/Encoding /WinAnsiEncoding /FirstChar 0 /LastChar 255 /Widths 6 0 R >>";

fn half_em_widths() -> Vec<u8> {
    format!("[{}]", "500 ".repeat(256)).into_bytes()
}

/// A PDF of one page per content stream, all in font /F1 (`font`).
fn pages_with_font(font: &str, contents: &[&str]) -> Vec<u8> {
    let mut objects = vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        (4, font.as_bytes().to_vec()),
        (6, half_em_widths()),
    ];
    let mut kids = String::new();
    for (i, content) in contents.iter().enumerate() {
        let page = 10 + 2 * i as i32;
        kids.push_str(&format!("{page} 0 R "));
        objects.push((
            page,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {} 0 R >>",
                page + 1
            )
            .into_bytes(),
        ));
        objects.push((page + 1, stream("", content.as_bytes())));
    }
    // (The pages inherit the tree's resources.)
    objects.push((
        2,
        format!(
            "<< /Type /Pages /Kids [{kids}] /Count {} /Resources << /Font << /F1 4 0 R >> >> >>",
            contents.len()
        )
        .into_bytes(),
    ));
    pdf(&objects)
}

fn text_of(content: &str) -> String {
    let read = extract_pdf_text(&pages_with_font(MEASURED_FONT, &[content]));
    assert_eq!(read.status, PdfTextStatus::Ok);
    read.pages.into_iter().next().unwrap_or_default()
}

#[test]
fn the_lecture_fixture_gives_its_polish_text_page_by_page() {
    let read = extract_pdf_text(WYKLAD);
    assert_eq!(read.status, PdfTextStatus::Ok);
    assert_eq!(
        read.pages,
        ["Wykład 3 — Zażółć gęślą jaźń", "", "Strona trzecia: żółw"]
    );
}

#[test]
fn the_contents_fixture_gives_a_line_for_each_text_object() {
    let read = extract_pdf_text(SPIS);
    assert_eq!(read.status, PdfTextStatus::Ok);
    assert_eq!(
        read.pages,
        [
            "Spis treści\nRozdział 2\nStrona WWW\nRozdział 3\nSkrypt\nZły adres\nProgram",
            "Rozdział 2: żółw",
            "Zażółć gęślą jaźń",
        ]
    );
}

#[test]
fn an_encrypted_file_is_locked_and_gives_no_text() {
    for file in [
        &include_bytes!("../../../../../tests/data/pdf/zaszyfrowany.pdf")[..],
        &include_bytes!("../../../../../tests/data/pdf/zaszyfrowany-rc4.pdf")[..],
        &include_bytes!("../../../../../tests/data/pdf/haslo-polskie.pdf")[..],
        // An owner password alone encrypts the text too.
        &include_bytes!("../../../../../tests/data/pdf/tylko-wlasciciel.pdf")[..],
    ] {
        let read = extract_pdf_text(file);
        assert_eq!(read.status, PdfTextStatus::Locked);
        assert!(read.pages.is_empty());
    }
}

#[test]
fn what_is_no_pdf_is_unreadable() {
    for data in [
        &b""[..],
        b"hello",
        b"PK\x03\x04 a zip",
        b"%PDF-1.7\n",
        b"%PDF-1.7\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>",
    ] {
        let read = extract_pdf_text(data);
        assert_eq!(read.status, PdfTextStatus::Unreadable, "{data:?}");
    }
}

#[test]
fn kerning_inside_a_word_is_no_space_and_a_gap_between_words_is_one() {
    assert_eq!(
        text_of("BT /F1 10 Tf 50 700 Td [(Hel) -20 (lo) -400 (wor) 30 (ld)] TJ ET"),
        "Hello world"
    );
    // Runs placed one by one: next to the last one's end, or apart from it.
    assert_eq!(
        text_of("BT /F1 10 Tf 50 700 Td (Hello) Tj 25 0 Td (!) Tj 10 0 Td (world) Tj ET"),
        "Hello! world"
    );
    // A space the text has itself is not doubled.
    assert_eq!(
        text_of("BT /F1 10 Tf 50 700 Td (Hello ) Tj 40 0 Td (world) Tj ET"),
        "Hello world"
    );
    // Each run a text object of its own, placed by the page's matrix.
    assert_eq!(
        text_of(
            "q 1 0 0 1 50 700 cm BT /F1 10 Tf (Za) Tj ET Q \
             q 1 0 0 1 60 700 cm BT /F1 10 Tf (\\277\\363\\263\\346) Tj ET Q \
             q 1 0 0 1 90 700 cm BT /F1 10 Tf (g\\352\\234l\\271) Tj ET Q"
        ),
        // WinAnsi's letters at these codes (the Polish ones need /Differences or /ToUnicode).
        "Za¿ó³æ gêœl¹"
    );
}

#[test]
fn lines_come_from_every_operator_that_moves_down() {
    assert_eq!(
        text_of(
            "BT /F1 10 Tf 12 TL 50 700 Td (one) Tj 0 -12 Td (two) Tj T* (three) Tj \
             (four) ' 0 0 (five) \" 0 -12 TD (six) Tj T* (seven) Tj ET \
             BT /F1 10 Tf 1 0 0 1 50 500 Tm (eight) Tj ET"
        ),
        "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight"
    );
}

#[test]
fn turned_text_is_read_along_its_own_baseline() {
    assert_eq!(
        text_of(
            "BT /F1 10 Tf 0 1 -1 0 300 100 Tm (up) Tj 0 1 -1 0 300 130 Tm (ward) Tj \
             0 1 -1 0 312 100 Tm (next) Tj ET"
        ),
        "up ward\nnext"
    );
    // A superscript stays on its line.
    assert_eq!(
        text_of("BT /F1 10 Tf 50 700 Td (E=mc) Tj /F1 6 Tf 20 4 Td (2) Tj ET"),
        "E=mc2"
    );
}

#[test]
fn a_font_without_widths_separates_the_runs_it_places() {
    let helvetica = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>";
    let read = extract_pdf_text(&pages_with_font(
        helvetica,
        &["BT /F1 10 Tf 50 700 Td [(Hel) -20 (lo)] TJ 60 0 Td (world) Tj ET"],
    ));
    assert_eq!(read.pages, ["Hello world"]);
}

#[test]
fn differences_and_ligatures_say_their_letters() {
    let font = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding << /Type /Encoding \
/BaseEncoding /WinAnsiEncoding /Differences [128 /lslash /zdotaccent 4 0 R /fi /uni017A \
200 /f_f_l] >> >>";
    let mut objects_content = String::from("BT /F1 10 Tf 50 700 Td ");
    objects_content.push_str("(\\200\\201\\202\\203 \\310 \\256) Tj ET");
    let read = extract_pdf_text(&pages_with_font(font, &[&objects_content]));
    // (The reference among the names is passed over; ® stays WinAnsi's.)
    assert_eq!(read.pages, ["łżfiź ffl ®"]);
}

#[test]
fn a_composite_font_without_a_unicode_map_gives_no_text_but_a_unicode_cmap_does() {
    let glyph_numbers = "<< /Type /Font /Subtype /Type0 /BaseFont /X /Encoding /Identity-H \
/DescendantFonts [<< /Type /Font /Subtype /CIDFontType2 /DW 500 >>] >>";
    let content = "BT /F1 10 Tf 50 700 Td <017C00F30142> Tj ET";
    assert_eq!(
        extract_pdf_text(&pages_with_font(glyph_numbers, &[content])).pages,
        [""]
    );
    let unicode = glyph_numbers.replace("/Identity-H", "/UniGB-UTF16-H");
    assert_eq!(
        extract_pdf_text(&pages_with_font(&unicode, &[content])).pages,
        ["żół"]
    );
}

#[test]
fn form_xobjects_are_read_where_they_are_drawn_and_never_without_end() {
    let objects = vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
        (
            3,
            b"<< /Type /Page /Parent 2 0 R /Contents 5 0 R /Resources << /Font << /F1 4 0 R >> \
              /XObject << /Head 7 0 R /Loop 8 0 R /Picture 9 0 R >> >> >>"
                .to_vec(),
        ),
        (4, MEASURED_FONT.as_bytes().to_vec()),
        (6, half_em_widths()),
        (
            5,
            stream(
                "",
                b"/Head Do BT /F1 10 Tf 50 700 Td (body) Tj ET /Loop Do /Picture Do /None Do",
            ),
        ),
        // Its own matrix puts it above the page's text; it has no resources of its own.
        (
            7,
            stream(
                "/Type /XObject /Subtype /Form /BBox [0 0 100 100] /Matrix [1 0 0 1 50 780]",
                b"BT /F1 10 Tf (header) Tj ET",
            ),
        ),
        // Draws itself.
        (
            8,
            stream(
                "/Type /XObject /Subtype /Form /BBox [0 0 100 100] \
                 /Resources << /Font << /F1 4 0 R >> /XObject << /Loop 8 0 R >> >>",
                b"BT /F1 10 Tf 50 600 Td (again) Tj ET /Loop Do /Loop Do /Loop Do",
            ),
        ),
        (
            9,
            stream(
                "/Type /XObject /Subtype /Image /Width 1 /Height 1",
                b"(not text) Tj",
            ),
        ),
    ];
    let read = extract_pdf_text(&pdf(&objects));
    assert_eq!(read.status, PdfTextStatus::Ok);
    let page = &read.pages[0];
    assert!(page.starts_with("header\nbody\nagain"), "{page}");
    assert!(!page.contains("not text"));
    assert!(page.matches("again").count() <= MAX_FORMS_PER_PAGE);
}

#[test]
fn an_inline_image_is_passed_over() {
    assert_eq!(
        text_of(
            "BT /F1 10 Tf 50 700 Td (before) Tj ET \
             BI /W 2 /H 1 /BPC 8 /CS /G ID (x)Tj EI\x00) Tj\n EI \
             BT /F1 10 Tf 50 680 Td (after) Tj ET"
        ),
        "before\nafter"
    );
}

/// Rows of `columns` bytes with the PNG "Up" filter (a cross-reference stream's /Predictor 12).
fn png_up(data: &[u8], columns: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut above = vec![0u8; columns];
    for row in data.chunks(columns) {
        out.push(2);
        for (i, &b) in row.iter().enumerate() {
            out.push(b.wrapping_sub(above[i]));
        }
        above = row.to_vec();
    }
    out
}

/// A PDF 1.5 file: the catalog, the pages and the font inside an object stream, the content
/// deflated, the cross-reference a stream with a PNG predictor.
fn pdf_with_object_stream(content: &str) -> Vec<u8> {
    let inside = [
        (1, "<< /Type /Catalog /Pages 2 0 R >>".to_owned()),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned()),
        (
            3,
            "<< /Type /Page /Parent 2 0 R /Contents 5 0 R /Resources << /Font << /F1 4 0 R >> >> >>"
                .to_owned(),
        ),
        (
            4,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                .to_owned(),
        ),
    ];
    let mut header = String::new();
    let mut bodies = String::new();
    for (num, body) in &inside {
        header.push_str(&format!("{num} {} ", bodies.len()));
        bodies.push_str(body);
        bodies.push('\n');
    }
    let object_stream = zlib(format!("{header}{bodies}").as_bytes());

    let mut out = b"%PDF-1.5\n".to_vec();
    let mut offsets = BTreeMap::new();
    let mut put = |out: &mut Vec<u8>, num: i32, body: Vec<u8>| {
        offsets.insert(num, out.len());
        out.extend_from_slice(format!("{num} 0 obj\n").as_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(b"\nendobj\n");
    };
    put(
        &mut out,
        5,
        stream("/Filter /FlateDecode", &zlib(content.as_bytes())),
    );
    put(
        &mut out,
        6,
        stream(
            &format!(
                "/Type /ObjStm /N {} /First {} /Filter [/FlateDecode]",
                inside.len(),
                header.len()
            ),
            &object_stream,
        ),
    );
    let xref_at = out.len();
    // Rows of 1 + 2 + 1 bytes: free; in stream 6 at an index; at an offset.
    let mut rows: Vec<u8> = vec![0, 0, 0, 0];
    for index in 0..4u8 {
        rows.extend_from_slice(&[2, 0, 6, index]);
    }
    for num in [5, 6] {
        let offset = u16::try_from(offsets[&num]).unwrap();
        rows.push(1);
        rows.extend_from_slice(&offset.to_be_bytes());
        rows.push(0);
    }
    rows.push(1);
    rows.extend_from_slice(&u16::try_from(xref_at).unwrap().to_be_bytes());
    rows.push(0);
    out.extend_from_slice(b"7 0 obj\n");
    out.extend_from_slice(&stream(
        "/Type /XRef /Size 8 /W [1 2 1] /Root 1 0 R /Filter /FlateDecode \
         /DecodeParms << /Predictor 12 /Columns 4 >>",
        &zlib(&png_up(&rows, 4)),
    ));
    out.extend_from_slice(format!("\nendobj\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
    out
}

#[test]
fn object_streams_and_a_cross_reference_stream_are_read() {
    let file = pdf_with_object_stream("BT /F1 12 Tf 72 720 Td (Gda\\361sk w strumieniu) Tj ET");
    let read = extract_pdf_text(&file);
    assert_eq!(read.status, PdfTextStatus::Ok);
    assert_eq!(read.pages, ["Gdañsk w strumieniu"]);
}

#[test]
fn an_object_stream_is_unpacked_once_for_all_its_objects() {
    let content = "BT /F1 12 Tf 72 720 Td (once) Tj ET";
    let file = pdf_with_object_stream(content);
    // Room for every stream of the file once (the cross-reference, the object stream of four
    // objects, the content) and no more: unpacking the object stream again for each of its
    // objects would spend it before the page is reached.
    let limits = Limits {
        max_objects: 1000,
        max_stream_bytes: 1 << 20,
        max_total_bytes: 600,
    };
    let read = extract_within(&file, &limits);
    assert_eq!(read.status, PdfTextStatus::Ok);
    assert_eq!(read.pages, ["once"]);
    // (The limit does stop a file that asks for more.)
    let tight = Limits {
        max_total_bytes: 100,
        ..limits
    };
    assert_ne!(extract_within(&file, &tight).pages, ["once"]);
}

#[test]
fn streams_that_never_end_are_not_searched_for_their_end_again_and_again() {
    // 20 000 pages, each with a content stream of its own whose /Length is wrong and that has
    // no "endstream" anywhere after it: found once that there is none, not once per stream.
    let mut objects = vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        (4, MEASURED_FONT.as_bytes().to_vec()),
        (6, half_em_widths()),
    ];
    let pages = 20_000;
    let mut kids = String::new();
    for i in 0..pages {
        let page = 10 + 2 * i;
        kids.push_str(&format!("{page} 0 R "));
        objects.push((
            page,
            format!("<< /Type /Page /Parent 2 0 R /Contents {} 0 R >>", page + 1).into_bytes(),
        ));
        objects.push((
            page + 1,
            b"<< /Length 999999999 >>\nstream\nBT /F1 10 Tf (x) Tj ET\nendstrea".to_vec(),
        ));
    }
    objects.push((
        2,
        format!(
            "<< /Type /Pages /Kids [{kids}] /Count {pages} /Resources << /Font << /F1 4 0 R >> >> >>"
        )
        .into_bytes(),
    ));
    let file = pdf(&objects);
    let started = std::time::Instant::now();
    let read = extract_pdf_text(&file);
    assert_eq!(read.status, PdfTextStatus::Ok);
    assert_eq!(read.pages.len(), pages as usize);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_file_with_a_broken_table_is_read_from_its_objects() {
    let good = pages_with_font(MEASURED_FONT, &["BT /F1 10 Tf 50 700 Td (repaired) Tj ET"]);
    let text = String::from_utf8_lossy(&good).into_owned();
    // The offset of the table is wrong; then the table and the trailer are gone altogether.
    let at = text.rfind("startxref").unwrap();
    let wrong_offset = format!("{}startxref\n7\n%%EOF\n", &text[..at]);
    assert_eq!(
        extract_pdf_text(wrong_offset.as_bytes()).pages,
        ["repaired"]
    );
    let no_table = &good[..text.rfind("xref\n0 ").unwrap()];
    assert_eq!(extract_pdf_text(no_table).pages, ["repaired"]);
    // A wrong /Length: the stream ends at its keyword.
    let wrong_length = text.replacen("/Length 39", "/Length 3", 1);
    assert_ne!(wrong_length, text);
    assert_eq!(
        extract_pdf_text(wrong_length.as_bytes()).pages,
        ["repaired"]
    );
}

#[test]
fn a_page_tree_that_loops_or_never_ends_is_walked_once() {
    let objects = vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        // Its own kid, twice, and its page twice.
        (
            2,
            b"<< /Type /Pages /Kids [2 0 R 3 0 R 2 0 R 3 0 R 9 0 R] /Count 5 >>".to_vec(),
        ),
        (
            3,
            b"<< /Type /Page /Parent 2 0 R /Contents 5 0 R /Resources << /Font << /F1 4 0 R >> >> >>"
                .to_vec(),
        ),
        (4, MEASURED_FONT.as_bytes().to_vec()),
        (6, half_em_widths()),
        (5, stream("", b"BT /F1 10 Tf 50 700 Td (once) Tj ET")),
    ];
    let read = extract_pdf_text(&pdf(&objects));
    assert_eq!(read.pages, ["once"]);
}

#[test]
fn a_page_keeps_no_more_text_than_a_record_does() {
    let mut content = String::from("BT /F1 10 Tf 12 TL 50 700 Td ");
    for _ in 0..30_000 {
        content.push_str("(dziesiec10) Tj T* ");
    }
    content.push_str("ET");
    let page = text_of(&content);
    let units = page.encode_utf16().count();
    assert!(units <= MAX_PAGE_UNITS, "{units}");
    assert!(units > MAX_PAGE_UNITS - 16, "{units}");
}

#[test]
fn damaged_and_hostile_files_end_without_a_panic() {
    // The fixtures cut at every length, and with bytes changed all over.
    for file in [WYKLAD, SPIS] {
        for cut in (0..file.len()).step_by(41) {
            let _ = extract_pdf_text(&file[..cut]);
        }
        for step in [7usize, 13, 101] {
            let mut changed = file.to_vec();
            for at in (0..changed.len()).step_by(step) {
                changed[at] = changed[at].wrapping_mul(31).wrapping_add(step as u8);
            }
            let _ = extract_pdf_text(&changed);
        }
    }
    let file = pdf_with_object_stream("BT /F1 12 Tf 72 720 Td (x) Tj ET");
    for cut in 0..file.len() {
        let _ = extract_pdf_text(&file[..cut]);
    }
    // Content of nothing but what a parser could fall over.
    for content in [
        "(".repeat(50_000),
        "[".repeat(50_000),
        "<<".repeat(50_000),
        "<".repeat(50_000),
        "BT /F1 1e999 Tf (a) Tj 1e308 1e308 Td (b) Tj ET".to_owned(),
        "q ".repeat(50_000) + "BT /F1 10 Tf (deep) Tj ET",
        "BI ID".to_owned(),
        "BT /F1 10 Tf [(a) -1e308 (b) nan (c)] TJ 0 0 0 0 0 0 Tm (zero) Tj ET".to_owned(),
        "/Nothing Do /F9 10 Tf (no font) Tj Q Q Q T* ' \" TJ Tj Tf Td cm".to_owned(),
    ] {
        let read = extract_pdf_text(&pages_with_font(MEASURED_FONT, &[&content]));
        assert_eq!(read.status, PdfTextStatus::Ok);
        assert_eq!(read.pages.len(), 1);
    }
}
