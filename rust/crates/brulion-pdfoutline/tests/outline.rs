//! The outline read from a PDF's bytes (`tst_pdfoutline`): files built here object by object — a
//! cross-reference table, one with wrong offsets, none, a cross-reference stream with its objects
//! in an object stream —, destinations of every kind, titles in every encoding, and hostile
//! outlines (loops, depth, many entries, encryption).

mod common;

use brulion_pdfoutline::{Entry, Limits, read_outline};
use common::{StreamFaults, Xref, b, bytes, lines, pdf_of, pdf_with, with_outline};

fn read(pdf: &[u8]) -> Vec<Entry> {
    read_outline(pdf, &Limits::default())
}

fn objs(items: &[&str]) -> Vec<Vec<u8>> {
    items.iter().map(|s| b(s)).collect()
}

#[test]
fn nested_outline() {
    // Two chapters, the first with two sections; destinations of each kind; Polish titles.
    for (name, xref) in [
        ("a cross-reference table", Xref::Table),
        ("its offsets wrong", Xref::WrongOffsets),
        ("no table at all", Xref::None),
        (
            "a cross-reference stream, objects in a stream",
            Xref::Stream,
        ),
    ] {
        let mut objects = with_outline(
            &objs(&[
                "<< /Title (Rozdzia\\233 1) /Parent 6 0 R /Next 10 0 R /First 8 0 R /Last 9 0 R /Count 2 /Dest [3 0 R /XYZ 0 842 0] >>",
                "<< /Title <FEFF017C00F3014200770020> /Parent 7 0 R /Next 9 0 R /Dest [4 0 R /XYZ 72 421 null] >>",
                "<< /Title (Sekcja \\(2\\)) /Parent 7 0 R /Prev 8 0 R /A << /S /GoTo /D [4 0 R /FitH 210.5] >> >>",
                "<< /Title (Rozdzia\\233 2) /Parent 6 0 R /Prev 7 0 R /Dest [5 0 R /Fit] >>",
            ]),
            "",
        );
        objects[5] = b("<< /Type /Outlines /First 7 0 R /Last 10 0 R /Count 2 >>");
        let got = read(&pdf_of(&objects, xref));
        assert_eq!(
            lines(&got),
            [
                "Rozdział 1 → 1 @0.00",
                "  żółw  → 2 @0.50",
                "  Sekcja (2) → 2 @0.75",
                "Rozdział 2 → 3",
            ],
            "{name}"
        );
    }
}

#[test]
fn destinations() {
    // (A name's #xx is its byte; "#2" without two hex digits is the sign itself.)
    // A named destination in the catalog's /Dests, one in the /Names tree (with /Kids and
    // /Limits), a page number instead of a page, /FitR's top, a link to another file, none.
    let mut objects = objs(&[
        "<< /Type /Catalog /Pages 2 0 R /Outlines 5 0 R /Dests 12 0 R /Names << /Dests 13 0 R >> >>",
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 600 800] >>",
        "<< /Type /Page /Parent 2 0 R >>",
        "<< /Type /Page /Parent 2 0 R >>",
        "<< /Type /Outlines /First 6 0 R /Last 11 0 R >>",
        "<< /Title (Stara nazwa) /Next 7 0 R /Dest /wstep >>",
        "<< /Title (Z drzewa) /Next 8 0 R /Dest (koniec) >>",
        "<< /Title (Numer strony) /Next 9 0 R /Dest [1 /FitR 0 0 100 600] >>",
        "<< /Title (Inny plik) /Next 10 0 R /A << /S /GoToR /F (inny.pdf) /D [0 /Fit] >> >>",
        "<< /Title (Nieznana nazwa) /Next 11 0 R /Dest (nie-ma) >>",
        "<< /Title (Grupa) /Next 15 0 R >>",
        "<< /wstep << /D [3 0 R /XYZ 0 400 0] >> >>",
        "<< /Kids [14 0 R] >>",
        "<< /Limits [(a) (z)] /Names [(alfa) [3 0 R /Fit] (koniec) [4 0 R /FitBH 200]] >>",
        "<< /Title (Nazwa z #) /Dest /na#C5#BCwa#2 >>",
    ]);
    objects[11] =
        bytes(&[b"<< /wstep << /D [3 0 R /XYZ 0 400 0] >> /na\xC5\xBCwa#2 [4 0 R /Fit] >>"]);
    assert_eq!(
        lines(&read(&pdf_of(&objects, Xref::Table))),
        [
            "Stara nazwa → 1 @0.50",
            "Z drzewa → 2 @0.75",
            "Numer strony → 2 @0.25",
            "Inny plik → 0",
            "Nieznana nazwa → 0",
            "Grupa → 0",
            "Nazwa z # → 2",
        ]
    );
}

#[test]
fn title_encodings() {
    let mut objects = with_outline(
        &objs(&[
            // UTF-8 with its BOM
            "<< /Title <EFBBBF5AC5BCC3B3C582C487> /Next 8 0 R >>",
            // PDFDocEncoding: Ł ł — € (2) and a backslash
            "<< /Title (\\225\\233\\204\\240 \\(2\\)\\\\) /Next 9 0 R >>",
            // continued lines, \r\n, octal
            "<< /Title (dwie\\\nlinie\\r\\noraz \\164ekst \\\r\ni dalej) >>",
        ]),
        "",
    );
    objects[5] = b("<< /Type /Outlines /First 7 0 R /Last 9 0 R >>");
    let got = read(&pdf_of(&objects, Xref::Table));
    assert_eq!(got.len(), 3);
    assert_eq!(got[0].title, "Zżółć");
    assert_eq!(got[1].title, "Łł—€ (2)\\");
    assert_eq!(got[2].title, "dwielinie\r\noraz tekst i dalej");
    // UTF-16BE to the last code unit: a surrogate pair, an odd last byte dropped, a BOM alone.
    let mut sixteen = with_outline(
        &objs(&[
            "<< /Title <FEFFD83DDE00017C> /Next 8 0 R >>",
            "<< /Title (\\376\\377\\001\\101\\000) /Next 9 0 R >>",
            "<< /Title <FEFF> >>",
        ]),
        "",
    );
    sixteen[5] = b("<< /Type /Outlines /First 7 0 R >>");
    let wide = read(&pdf_of(&sixteen, Xref::Table));
    assert_eq!(wide.len(), 3);
    assert_eq!(wide[0].title, "😀ż");
    assert_eq!(wide[1].title, "Ł"); // (FE FF 01 41 00: the odd last byte dropped)
    assert_eq!(wide[2].title, "");
}

#[test]
fn hostile() {
    // (name, the entries, how many are read)
    let rows: Vec<(&str, Vec<&str>, usize)> = vec![
        // Two entries each other's /Next, the first its own /First child (tst_pdfpages' looping
        // outline).
        (
            "a loop",
            vec![
                "<< /Title (Raz) /Next 8 0 R /First 7 0 R /Dest [3 0 R /Fit] >>",
                "<< /Title (Dwa) /Next 7 0 R /Dest [3 0 R /Fit] >>",
            ],
            2,
        ),
        (
            "a child that is its parent's sibling",
            vec![
                "<< /Title (A) /First 8 0 R /Next 8 0 R >>",
                "<< /Title (B) /Next 7 0 R >>",
            ],
            2,
        ),
        (
            "a missing object",
            vec!["<< /Title (A) /Next 99 0 R /First 98 0 R >>"],
            1,
        ),
        (
            "no title, a number for a title",
            vec!["<< /Next 8 0 R >>", "<< /Title 5 >>"],
            2,
        ),
        ("not a dictionary", vec!["[1 2 3]"], 0),
    ];
    for (name, entries, expected) in rows {
        let pdf = pdf_of(&with_outline(&objs(&entries), ""), Xref::Table);
        assert_eq!(read(&pdf).len(), expected, "{name}");
    }
}

#[test]
fn deep_and_long() {
    // 40 levels deep: at most max_depth; 6000 siblings: at most max_items.
    let deep: Vec<Vec<u8>> = (0..40)
        .map(|i| {
            b(&format!(
                "<< /Title (Poziom {i}) /First {} 0 R /Dest [3 0 R /Fit] >>",
                8 + i
            ))
        })
        .collect();
    let d = read(&pdf_of(&with_outline(&deep, ""), Xref::Table));
    assert_eq!(d.len(), 32);
    assert_eq!(d.last().map(|e| e.level), Some(31));
    let many: Vec<Vec<u8>> = (0..6000)
        .map(|i| b(&format!("<< /Title (Wpis) /Next {} 0 R >>", 8 + i)))
        .collect();
    let many_pdf = pdf_of(&with_outline(&many, ""), Xref::Table);
    assert_eq!(read(&many_pdf).len(), 5000);
    let small = Limits {
        max_items: 10,
        max_depth: 3,
        ..Limits::default()
    };
    assert_eq!(read_outline(&many_pdf, &small).len(), 10);
    let deep_pdf = pdf_of(&with_outline(&deep, ""), Xref::Table);
    assert_eq!(read_outline(&deep_pdf, &small).len(), 3);
}

#[test]
fn a_real_file() {
    // tests/data/pdf/spis.pdf, written by Qt's own PDF writer and poppler-checked (tst_pdfpages
    // outline): the same entries, levels, pages and places.
    let path = format!(
        "{}/../../../tests/data/pdf/spis.pdf",
        env!("CARGO_MANIFEST_DIR")
    );
    let pdf = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let got = read(&pdf);
    assert_eq!(got.len(), 5);
    let titles = [
        "Wstęp",
        "Rozdział 2 — żółw",
        "Podrozdział 2.1",
        "Rozdział 3",
        "Bez celu",
    ];
    let levels = [0, 0, 1, 0, 0];
    let pages = [1, 2, 2, 3, 0];
    for i in 0..5 {
        assert_eq!(got[i].title, titles[i]);
        assert_eq!(got[i].level, levels[i]);
        assert_eq!(got[i].page, pages[i]);
    }
    assert!(got[0].top < 0.01);
    assert!((got[1].top - 0.5).abs() < 0.02, "{}", got[1].top);
    assert!(got[2].top < 0.01);
    assert!((got[3].top - 142.0 / 842.0).abs() < 0.02, "{}", got[3].top);
    assert_eq!(got[4].top, -1.0);
}

#[test]
fn broken_streams() {
    // (name, the object stream's /Length, the xref stream's /W, how many entries)
    let rows: Vec<(&str, &str, &str, usize)> = vec![
        ("as it should be", "", "", 4),
        // Its /Length an object inside the very stream: no endless loop, "endstream" found
        // instead.
        ("its length inside itself", "2 0 R", "", 4),
        ("its length too long", "999999", "", 4),
        ("its length a word", "/Duzo", "", 4),
        // Rows it cannot read: the objects are only inside the object stream, so none.
        ("two widths", "", "[1 4]", 0),
        ("no widths", "", "[0 0 0]", 0),
    ];
    for (name, length, widths, expected) in rows {
        let mut objects = with_outline(
            &objs(&[
                "<< /Title (A) /Next 8 0 R /First 10 0 R >>",
                "<< /Title (B) /Next 9 0 R >>",
                "<< /Title (C) >>",
                "<< /Title (A.1) >>",
            ]),
            "",
        );
        objects[5] = b("<< /Type /Outlines /First 7 0 R >>");
        let faults = StreamFaults {
            obj_stm_length: b(length),
            widths: b(widths),
        };
        let pdf = pdf_with(&objects, Xref::Stream, b"", &faults);
        assert_eq!(read(&pdf).len(), expected, "{name}");
    }
}

#[test]
fn destination_edges() {
    // Pages without any /MediaBox (no top then), a page number past the last or below the first,
    // destinations too short for their top, a /Names array of an odd length.
    let objects = objs(&[
        "<< /Type /Catalog /Pages 2 0 R /Outlines 4 0 R /Names << /Dests 12 0 R >> >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R >>",
        "<< /Type /Outlines /First 5 0 R >>",
        "<< /Title (Bez rozmiaru) /Next 6 0 R /Dest [3 0 R /XYZ 0 400 0] >>",
        "<< /Title (Za daleko) /Next 7 0 R /Dest [1 /Fit] >>",
        "<< /Title (Ujemna) /Next 8 0 R /Dest [-1 /Fit] >>",
        "<< /Title (Krotka) /Next 9 0 R /Dest [3 0 R /XYZ 0] >>",
        "<< /Title (Sama strona) /Next 10 0 R /Dest [3 0 R] >>",
        "<< /Title (Nieparzyste) /Next 11 0 R /Dest (b) >>",
        "<< /Title (\\200\\177\\240\\241) /Dest [0 /FitR 0 0 1] >>",
        "<< /Names [(a) [3 0 R /Fit] (b)] >>",
    ]);
    assert_eq!(
        lines(&read(&pdf_of(&objects, Xref::Table))),
        [
            "Bez rozmiaru → 1",
            "Za daleko → 0",
            "Ujemna → 0",
            "Krotka → 1",
            "Sama strona → 1",
            "Nieparzyste → 0",
            "•\u{7f}€¡ → 1",
        ]
    );
}

#[test]
fn damaged_files() {
    // Every prefix of a file, every byte of it changed, trailing junk past startxref's window:
    // never a crash, never more entries than the file has.
    let mut objects = with_outline(
        &objs(&[
            "<< /Title (Raz) /Next 8 0 R /Dest [3 0 R /XYZ 0 421 0] >>",
            "<< /Title (Dwa \\\r3) /First 9 0 R >>",
            "<< /Title <FEFF0141> >>",
        ]),
        "",
    );
    objects[5] = b("<< /Type /Outlines /First 7 0 R >>");
    for kind in [Xref::Table, Xref::Stream] {
        let whole = pdf_of(&objects, kind);
        assert_eq!(read(&whole).len(), 3);
        for n in (0..whole.len()).step_by(3) {
            assert!(read(&whole[..n]).len() <= 3);
        }
        for at in (0..whole.len()).step_by(2) {
            for c in b"()<>[\\/9 " {
                let mut changed = whole.clone();
                changed[at] = *c;
                assert!(read(&changed).len() <= 3);
            }
        }
        let junk = bytes(&[&whole, &[b' '; 2000]]);
        assert_eq!(read(&junk).len(), if kind == Xref::Table { 3 } else { 0 });
    }
    // (a line continued by CR alone)
    assert_eq!(read(&pdf_of(&objects, Xref::Table))[1].title, "Dwa 3");
    // A dictionary closed by a single '>': not one.
    let single = with_outline(&objs(&["<< /Title (A) /Dest [3 0 R /Fit] > >>"]), "");
    assert!(read(&pdf_of(&single, Xref::Table)).is_empty());
}

#[test]
fn no_outline() {
    // No /Outlines, an encrypted file, garbage, an empty file, arrays nested past any sense.
    let plain = objs(&[
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [] /Count 0 >>",
    ]);
    assert!(read(&pdf_of(&plain, Xref::Table)).is_empty());
    let objects = with_outline(&objs(&["<< /Title (Tajne) >>"]), "");
    assert_eq!(read(&pdf_of(&objects, Xref::Table)).len(), 1);
    assert!(
        read(&pdf_with(
            &objects,
            Xref::Table,
            b"/Encrypt 99 0 R",
            &StreamFaults::default()
        ))
        .is_empty()
    );
    assert!(read(b"to nie jest PDF").is_empty());
    assert!(read(b"").is_empty());
    let nested = with_outline(
        &[bytes(&[b"<< /Title (A) /Dest ", &[b'['; 100_000], b" >>"])],
        "",
    );
    assert!(read(&pdf_of(&nested, Xref::Table)).len() <= 1);
    let unfinished = with_outline(&objs(&["<< /Title (Niedokończony"]), "");
    assert!(read(&pdf_of(&unfinished, Xref::Table)).len() <= 1);
}

#[test]
fn a_chain_of_pages_deeper_than_any_recursion() {
    // /Pages nodes, each the only kid of the one before, deeper than any recursion could go.
    let nodes = 100_000;
    let mut objects = vec![
        b("<< /Type /Catalog /Pages 2 0 R /Outlines 3 0 R >>"),
        b("<< /Type /Pages /Kids [4 0 R] /Count 1 >>"),
        b("<< /Type /Outlines /First 4 0 R >>"),
    ];
    // (Object 4 is the outline's entry and the first node of the chain at once.)
    for i in 0..nodes {
        objects.push(b(&format!(
            "<< /Title (X) /Kids [{} 0 R] /Next {} 0 R /Dest [4 0 R /Fit] >>",
            5 + i,
            5 + i
        )));
    }
    let got = read(&pdf_of(&objects, Xref::Table));
    assert!(got.len() <= 5000);
}
