//! Annotations made in Brulion (`tst_pdfoutline`: annotationsAdded, annotationsKeepThePagesOwn,
//! annotationsExactBytes, annotationsChanged, textLayer, annotationsRefused).

mod common;

use brulion_pdfoutline::{
    AnnotateError, Annotation, AnnotationChange, ChangeKind, LayerWord, Limits, NewAnnotation,
    NewAnnotationKind, PageText, add_annotations, add_text_layer, change_annotations,
    read_annotations, read_outline,
};
use brulion_qt::geom::Rect;
use common::{StreamFaults, Xref, b, lines, pdf_of, pdf_with, with_outline};
use jiff::civil::date;

fn objs(items: &[&str]) -> Vec<Vec<u8>> {
    items.iter().map(|s| b(s)).collect()
}

fn highlight(page: i32, area: Rect, text: &str) -> NewAnnotation {
    NewAnnotation {
        kind: NewAnnotationKind::Highlight,
        page,
        areas: vec![area],
        text: text.to_owned(),
        author: "Łucja".to_owned(),
        when: Some(date(2026, 11, 28).at(18, 30, 0, 0)),
        ..NewAnnotation::default()
    }
}

fn add(pdf: &[u8], annotations: &[NewAnnotation]) -> Result<Vec<u8>, AnnotateError> {
    add_annotations(pdf, annotations, &Limits::default())
}

fn read(pdf: &[u8]) -> Vec<Annotation> {
    read_annotations(pdf, &Limits::default())
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|w| w == needle.as_bytes())
}

fn last_index_of(haystack: &[u8], needle: &str) -> Option<usize> {
    haystack
        .windows(needle.len())
        .rposition(|w| w == needle.as_bytes())
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn annotations_added() {
    // A highlight on page 2 and a note on page 3 (landscape): appended, the file before them
    // untouched; read back where they were put; the outline still read.
    for (name, xref) in [
        ("a cross-reference table", Xref::Table),
        (
            "a cross-reference stream, pages in an object stream",
            Xref::Stream,
        ),
    ] {
        let objects = with_outline(
            &[b"<< /Title (Wst\xeap) /Parent 6 0 R /Dest [3 0 R /Fit] >>".to_vec()],
            "",
        );
        let pdf = pdf_of(&objects, xref);
        let mut note = highlight(
            3,
            Rect::new(0.1, 0.2, 0.0, 0.0),
            "Notatka (z nawiasem) — żółw",
        );
        note.kind = NewAnnotationKind::Note;
        let out = add(
            &pdf,
            &[highlight(2, Rect::new(0.1, 0.5, 0.8, 0.02), "Ważne"), note],
        )
        .unwrap_or_else(|e| panic!("{name}: {}", e.code()));
        assert!(out.starts_with(&pdf), "{name}");
        assert!(out.ends_with(b"%%EOF\n"));
        let got = read(&out);
        assert_eq!(got.len(), 2, "{name}");
        assert_eq!(got[0].page, 2);
        assert_eq!(got[0].kind, "Highlight");
        assert_eq!(got[0].text, "Ważne");
        assert_eq!(got[0].author, "Łucja");
        let area = got[0].area;
        assert!(
            near(area.top(), 0.5)
                && near(area.left(), 0.1)
                && near(area.width(), 0.8)
                && near(area.height(), 0.02),
            "{} {} {} {}",
            area.left(),
            area.top(),
            area.width(),
            area.height()
        );
        assert_eq!(got[1].page, 3);
        assert_eq!(got[1].kind, "Text");
        assert_eq!(got[1].text, "Notatka (z nawiasem) — żółw");
        assert!(near(got[1].area.left(), 0.1) && near(got[1].area.top(), 0.2));
        assert_eq!(
            lines(&read_outline(&out, &Limits::default())),
            lines(&read_outline(&pdf, &Limits::default()))
        );
        assert!(read(&pdf).is_empty());
        // Again on the updated file: a second update after the first, both read.
        let twice = add(
            &out,
            &[highlight(2, Rect::new(0.2, 0.1, 0.3, 0.05), "Druga")],
        )
        .expect("a second update");
        assert!(twice.starts_with(&out));
        let all = read(&twice);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].text, "Ważne");
        assert_eq!(all[1].text, "Druga");
    }
}

#[test]
fn annotations_keep_the_pages_own() {
    // A page's own /Annots — written in it, or an array object of its own — stay, the new after
    // them.
    let mut objects = with_outline(
        &objs(&[
            "<< /Title (A) /Parent 6 0 R /Dest [3 0 R /Fit] >>",
            "<< /Type /Annot /Subtype /Text /Rect [10 10 30 30] /Contents (Stara) >>",
            "[8 0 R]",
        ]),
        "",
    );
    objects[2] = b("<< /Type /Page /Parent 2 0 R /Annots [8 0 R] >>");
    objects[3] = b("<< /Type /Page /Parent 2 0 R /Annots 9 0 R >>");
    let out = add(
        &pdf_of(&objects, Xref::Table),
        &[
            highlight(1, Rect::new(0.1, 0.1, 0.1, 0.1), "Nowa 1"),
            highlight(2, Rect::new(0.1, 0.1, 0.1, 0.1), "Nowa 2"),
        ],
    )
    .expect("annotated");
    let texts: Vec<String> = read(&out)
        .iter()
        .map(|a| format!("{} {}", a.page, a.text))
        .collect();
    assert_eq!(texts, ["1 Stara", "1 Nowa 1", "2 Stara", "2 Nowa 2"]);
}

/// The update's bytes: every new or changed object where its cross-reference entry says, the
/// places in PDF units (a MediaBox not at the origin; none at all: US Letter), names escaped.
#[test]
fn annotations_exact_bytes() {
    let mut objects = with_outline(
        &objs(&["<< /Title (A) /Parent 6 0 R /Dest [3 0 R /Fit] >>"]),
        "",
    );
    objects[1] = b("<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>");
    objects[2] =
        b("<< /Type /Page /Parent 2 0 R /MediaBox [10 20 605 862] /Dziwna#20nazwa /A#23B >>");
    objects[3] = b("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 0 0] >>");
    objects[4] = b("<< /Type /Page /Parent 2 0 R >>"); // (no longer a kid)
    let mut note = highlight(2, Rect::new(0.5, 0.5, 0.0, 0.0), "x");
    note.kind = NewAnnotationKind::Note;
    let first = highlight(1, Rect::new(0.1, 0.5, 0.8, 0.02), "y");
    let mut corner = highlight(1, Rect::new(0.1, 0.2, 0.0, 0.0), "z");
    corner.kind = NewAnnotationKind::Note;
    let pdf = pdf_of(&objects, Xref::Table);
    let out = add(&pdf, &[first.clone(), corner, note]).expect("annotated");
    let update = &out[pdf.len()..];
    let shown = String::from_utf8_lossy(update);
    assert!(
        contains(
            update,
            "/QuadPoints [69.5 441 545.5 441 69.5 424.16 545.5 424.16]"
        ),
        "{shown}"
    );
    assert!(contains(update, "/Rect [69.5 424.16 545.5 441]"), "{shown}");
    assert!(contains(update, "/Rect [69.5 673.6 89.5 693.6]"), "{shown}");
    assert!(contains(update, "/Rect [306 376 326 396]"), "{shown}"); // (US Letter's middle)
    assert!(contains(update, "/Dziwna#20nazwa /A#23B"), "{shown}");
    assert!(contains(update, "/Subtype /Highlight") && contains(update, "/Subtype /Text"));
    assert!(contains(update, "/M <443a3230323631313238313833303030>")); // D:20261128183000
    // The table: each entry's offset at its object's "num gen obj".
    let table = last_index_of(&out, "\nxref\n").expect("a table") + 1;
    assert!(table > pdf.len());
    let startxref = last_index_of(&out, "startxref\n").expect("startxref");
    let written: usize = String::from_utf8_lossy(&out[startxref + 10..])
        .lines()
        .next()
        .and_then(|l| l.parse().ok())
        .expect("an offset");
    assert_eq!(written, table);
    let trailer_at = table + last_index_of(&out[table..], "trailer").expect("a trailer");
    let text = String::from_utf8_lossy(&out[table..trailer_at]).into_owned();
    let mut entries = 0;
    let mut num = 0usize;
    for row in text.split('\n').skip(1) {
        let parts: Vec<&str> = row.trim().split(' ').collect();
        if parts.len() == 2 {
            num = parts[0].parse().expect("a number");
            continue;
        }
        if parts.len() != 3 {
            continue;
        }
        assert_eq!(row.len(), 19); // (+ the \n split off: 20 bytes)
        let at: usize = parts[0].parse().expect("an offset");
        let expected = format!(
            "{num} {} obj",
            parts[1].parse::<u32>().expect("a generation")
        );
        assert!(
            out[at..].starts_with(expected.as_bytes()),
            "{} for {expected}",
            String::from_utf8_lossy(&out[at..at + 30])
        );
        num += 1;
        entries += 1;
    }
    assert_eq!(entries, 5); // three annotations, two pages
    let last = last_index_of(&pdf, "startxref").expect("startxref");
    let prev: String = String::from_utf8_lossy(&pdf[last + 10..])
        .lines()
        .next()
        .expect("a line")
        .to_owned();
    assert!(contains(&out, &format!("/Prev {prev}")));
    // A file without startxref (no table at all): it cannot be updated.
    assert_eq!(
        add(&pdf_of(&objects, Xref::None), &[first]).err(),
        Some(AnnotateError::Unreadable)
    );
}

/// Removing and changing annotations: the page's own (an object, or written in its /Annots) and
/// Brulion's, by their indexes; an incremental update again.
#[test]
fn annotations_changed() {
    let mut objects = with_outline(
        &objs(&[
            "<< /Title (A) /Parent 6 0 R /Dest [3 0 R /Fit] >>",
            "<< /Type /Annot /Subtype /Text /Rect [10 10 30 30] /Contents (Stara) >>",
        ]),
        "",
    );
    objects[2] = b(
        "<< /Type /Page /Parent 2 0 R /Annots [8 0 R << /Type /Annot /Subtype /Text /Rect [40 40 60 60] /Contents (Wpisana) >>] >>",
    );
    let pdf = pdf_of(&objects, Xref::Table);
    let added = add(
        &pdf,
        &[highlight(1, Rect::new(0.1, 0.1, 0.2, 0.05), "Nowa")],
    )
    .expect("added");
    let got = read(&added);
    assert_eq!(got.len(), 3);
    assert_eq!(got[2].index, 2);
    let change = |kind, page, index, text: &str| AnnotationChange {
        kind,
        page,
        index,
        text: text.to_owned(),
    };
    let limits = Limits::default();
    let changed = change_annotations(
        &added,
        &[
            change(ChangeKind::SetText, 1, 0, "Poprawiona — żółw"),
            change(ChangeKind::SetText, 1, 1, "Też"),
            change(ChangeKind::Remove, 1, 2, ""),
        ],
        &limits,
    )
    .unwrap_or_else(|e| panic!("{}", e.code()));
    assert!(changed.starts_with(&added));
    let got = read(&changed);
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].text, "Poprawiona — żółw");
    assert_eq!(got[1].text, "Też");
    // Two removals of one page by the old indexes; then an empty text removes /Contents.
    let fewer = change_annotations(
        &added,
        &[
            change(ChangeKind::Remove, 1, 0, ""),
            change(ChangeKind::Remove, 1, 2, ""),
        ],
        &limits,
    )
    .expect("two removals");
    let got = read(&fewer);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].text, "Wpisana");
    let blank = change_annotations(&fewer, &[change(ChangeKind::SetText, 1, 0, "")], &limits)
        .expect("a blank text");
    assert_eq!(read(&blank)[0].text, "");
    // What is none: said, nothing made.
    assert_eq!(
        change_annotations(&added, &[change(ChangeKind::Remove, 1, 7, "")], &limits).err(),
        Some(AnnotateError::Annotation)
    );
    assert_eq!(
        change_annotations(&added, &[change(ChangeKind::Remove, 1, -1, "")], &limits).err(),
        Some(AnnotateError::Annotation)
    );
    assert_eq!(
        change_annotations(&added, &[change(ChangeKind::Remove, 9, 0, "")], &limits).err(),
        Some(AnnotateError::Page)
    );
    assert_eq!(
        change_annotations(&added, &[], &limits).as_deref(),
        Ok(&added[..])
    );
}

/// "Make searchable": a scan's recognized words over its page as invisible text — the page's own
/// content wrapped in q … Q, a font of its own in its resources (inherited ones kept).
#[test]
fn text_layer() {
    let mut objects = with_outline(
        &objs(&[
            "<< /Title (A) /Parent 6 0 R /Dest [3 0 R /Fit] >>",
            "<< /Length 16 >>\nstream\n1 0 0 1 50 50 cm\nendstream",
            "<< /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Times-Roman >> >> >>",
        ]),
        "",
    );
    objects[1] = b(
        "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 /MediaBox [0 0 595 842] /Resources 9 0 R >>",
    );
    objects[2] = b("<< /Type /Page /Parent 2 0 R /Contents 8 0 R >>");
    let pdf = pdf_of(&objects, Xref::Table);
    let limits = Limits::default();
    let word = |text: &str, area: Rect| LayerWord {
        text: text.to_owned(),
        area,
    };
    let out = add_text_layer(
        &pdf,
        &[PageText {
            page: 1,
            words: vec![
                word("Żółw", Rect::new(0.1, 0.1, 0.2, 0.02)),
                word("(nawias)\\", Rect::new(0.4, 0.1, 0.3, 0.02)),
                word("日本", Rect::new(0.1, 0.2, 0.1, 0.02)),
            ],
        }],
        &limits,
    )
    .unwrap_or_else(|e| panic!("{}", e.code()));
    assert!(out.starts_with(&pdf));
    let update = &out[pdf.len()..];
    let shown = String::from_utf8_lossy(update);
    assert!(contains(update, "3 Tr"), "{shown}");
    assert!(contains(update, "(\\217\\363\\206w) Tj"), "{shown}"); // Żółw in the font's encoding
    assert!(contains(update, "(\\(nawias\\)\\\\) Tj"), "{shown}"); // escaped
    assert!(contains(update, "(??) Tj"), "{shown}"); // no glyphs for them
    assert!(
        contains(update, "/Differences [128 /aogonek /Aogonek /cacute"),
        "{shown}"
    );
    assert!(contains(update, "/BaseFont /Helvetica"), "{shown}");
    // The page: its own content between a q and a Q, the words after; the inherited font kept.
    assert!(contains(update, "/Contents ["), "{shown}");
    assert!(contains(update, " 8 0 R "), "{shown}");
    assert!(
        contains(update, "/F1 <<") && contains(update, "/BrulionOcr "),
        "{shown}"
    );
    // A word's place: x of its box's left in PDF units, its baseline near the box's bottom.
    // (0.1·595; the bottom 842 − 0.12·842, + 0.2 of the size)
    assert!(contains(update, "1 0 0 1 59.5 744.328 Tm"), "{shown}");
    // The outline and the annotations still read; a page that is none refused.
    assert_eq!(
        lines(&read_outline(&out, &limits)),
        lines(&read_outline(&pdf, &limits))
    );
    let nowhere = PageText {
        page: 7,
        words: vec![word("x", Rect::new(0.0, 0.0, 0.1, 0.1))],
    };
    assert_eq!(
        add_text_layer(&pdf, &[nowhere], &limits).err(),
        Some(AnnotateError::Page)
    );
    assert_eq!(add_text_layer(&pdf, &[], &limits).as_deref(), Ok(&pdf[..]));
}

#[test]
fn annotations_refused() {
    let pdf = pdf_of(
        &with_outline(
            &objs(&["<< /Title (A) /Parent 6 0 R /Dest [3 0 R /Fit] >>"]),
            "",
        ),
        Xref::Table,
    );
    let code = |r: Result<Vec<u8>, AnnotateError>| r.err().map(AnnotateError::code);
    assert_eq!(
        code(add(
            &pdf,
            &[highlight(4, Rect::new(0.0, 0.0, 0.1, 0.1), "x")]
        )),
        Some("page")
    );
    assert!(add(&pdf, &[highlight(0, Rect::new(0.0, 0.0, 0.1, 0.1), "x")]).is_err());
    let encrypted = pdf_with(
        &with_outline(&[], ""),
        Xref::Table,
        b"/Encrypt 99 0 R",
        &StreamFaults::default(),
    );
    assert_eq!(
        code(add(&encrypted, &[highlight(1, Rect::default(), "x")])),
        Some("encrypted")
    );
    assert!(read(&encrypted).is_empty());
    assert_eq!(
        code(add(
            b"to nie jest PDF",
            &[highlight(1, Rect::default(), "x")]
        )),
        Some("not-pdf")
    );
    assert!(read(b"to nie jest PDF").is_empty());
    // Nothing to add: the file as it was.
    assert_eq!(add(&pdf, &[]).as_deref(), Ok(&pdf[..]));
}
