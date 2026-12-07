//! Port of `tests/app/pdf/tst_pdftextlayer.cpp` plus real PDF fixture tests for OCR text layers,
//! outline extraction, and annotation persistence via `brulion-pdfoutline`.

use std::path::PathBuf;

use brulion_app_pdf::annotations::{
    AnnotateError, AnnotationChange, ChangeKind, NewAnnotation, NewAnnotationKind, add_annotations,
    change_annotations, read_annotations,
};
use brulion_app_pdf::{apply_ocr_text_layer, outline_items_from_pdf_bytes, text_layer_of};
use brulion_attachments::{Page, PageSource, Word};
use brulion_qt::geom::Rect;

fn fixture_bytes(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/data/pdf")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

#[test]
fn words() {
    let scanned = Page {
        source: PageSource::Ocr,
        text: "Zażółć gęślą\njaźń".to_owned(),
        ocr_languages: String::new(),
        words: vec![
            Word {
                start: 0,
                length: 6,
                bounds: Rect::new(0.1, 0.1, 0.2, 0.02),
            },
            Word {
                start: 7,
                length: 5,
                bounds: Rect::new(0.35, 0.1, 0.2, 0.02),
            },
            Word {
                start: 13,
                length: 4,
                bounds: Rect::new(0.1, 0.13, 0.1, 0.02),
            },
            Word {
                start: 15,
                length: 40,
                bounds: Rect::new(0.5, 0.5, 0.1, 0.1),
            }, // past end
            Word {
                start: 3,
                length: 0,
                bounds: Rect::new(0.5, 0.5, 0.1, 0.1),
            }, // empty
        ],
    };
    let layered = Page {
        source: PageSource::TextLayer,
        text: "Ma już tekst".to_owned(),
        ocr_languages: String::new(),
        words: Vec::new(),
    };
    let nothing = Page {
        source: PageSource::Ocr,
        text: String::new(),
        ocr_languages: String::new(),
        words: Vec::new(),
    };

    let layer = text_layer_of(&[(1, layered), (2, scanned), (3, nothing)]);
    assert_eq!(layer.len(), 1);
    assert_eq!(layer[0].page, 2);
    let texts: Vec<&str> = layer[0].words.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(texts, vec!["Zażółć", "gęślą", "jaźń"]);
    assert_eq!(layer[0].words[2].area, Rect::new(0.1, 0.13, 0.1, 0.02));
    assert!(text_layer_of(&[]).is_empty());
}

#[test]
fn words_utf16_astral_and_negative_bounds() {
    // "😀 żółw": emoji takes 2 UTF-16 units, space at 2, "żółw" at 3..7.
    let scanned = Page {
        source: PageSource::Ocr,
        text: "😀 żółw".to_owned(),
        ocr_languages: String::new(),
        words: vec![
            Word {
                start: 0,
                length: 2,
                bounds: Rect::new(0.1, 0.1, 0.05, 0.05),
            },
            Word {
                start: 3,
                length: 4,
                bounds: Rect::new(0.2, 0.1, 0.2, 0.05),
            },
            Word {
                start: -1,
                length: 2,
                bounds: Rect::new(0.0, 0.0, 0.1, 0.1),
            },
            // Hostile range splitting a surrogate pair becomes U+FFFD instead of panicking.
            Word {
                start: 0,
                length: 1,
                bounds: Rect::new(0.0, 0.0, 0.1, 0.1),
            },
        ],
    };
    let layer = text_layer_of(&[(1, scanned)]);
    assert_eq!(layer.len(), 1);
    let texts: Vec<&str> = layer[0].words.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(texts, vec!["😀", "żółw", "\u{FFFD}"]);
}

#[test]
fn apply_ocr_text_layer_and_annotations_on_fixtures() {
    let wyklad = fixture_bytes("wyklad.pdf");
    let scanned = Page {
        source: PageSource::Ocr,
        text: "Zażółć gęślą".to_owned(),
        ocr_languages: "pol".to_owned(),
        words: vec![
            Word {
                start: 0,
                length: 6,
                bounds: Rect::new(0.1, 0.1, 0.2, 0.03),
            },
            Word {
                start: 7,
                length: 5,
                bounds: Rect::new(0.32, 0.1, 0.18, 0.03),
            },
        ],
    };
    let updated = apply_ocr_text_layer(&wyklad, &[(2, scanned.clone())])
        .expect("OCR layer should apply to unencrypted PDF")
        .expect("non-empty OCR words should produce updated bytes");
    assert!(updated.len() > wyklad.len());
    assert!(updated.starts_with(&wyklad));

    // No OCR pages -> Ok(None).
    assert_eq!(apply_ocr_text_layer(&wyklad, &[]), Ok(None));

    // Encrypted fixture is refused cleanly.
    let encrypted = fixture_bytes("zaszyfrowany.pdf");
    assert_eq!(
        apply_ocr_text_layer(&encrypted, &[(1, scanned)]),
        Err(AnnotateError::Encrypted)
    );

    // Real outline from tests/data/pdf/spis.pdf.
    let spis = fixture_bytes("spis.pdf");
    let outline = outline_items_from_pdf_bytes(&spis);
    assert_eq!(outline.len(), 5);
    assert_eq!(outline[1].title, "Rozdział 2 — żółw");
    assert_eq!(outline[1].page, 2);
    assert!((outline[1].top - 0.5).abs() < 0.02);
    assert_eq!(outline[2].level, 1);
    assert_eq!(outline[4].page, 0);

    // Add, read back, and edit a highlight annotation on wyklad.pdf.
    let ann = NewAnnotation {
        kind: NewAnnotationKind::Highlight,
        page: 1,
        areas: vec![Rect::new(0.1, 0.1, 0.4, 0.04)],
        text: "Ważna uwaga — żółw".to_owned(),
        author: "Janusz".to_owned(),
        when: None,
        red: 1.0,
        green: 0.85,
        blue: 0.2,
    };
    let with_ann = add_annotations(&wyklad, &[ann], &Default::default()).expect("add annotation");
    let read = read_annotations(&with_ann, &Default::default());
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].page, 1);
    assert_eq!(read[0].kind, "Highlight");
    assert_eq!(read[0].text, "Ważna uwaga — żółw");

    let edited = change_annotations(
        &with_ann,
        &[AnnotationChange {
            kind: ChangeKind::SetText,
            page: 1,
            index: read[0].index as i32,
            text: "Poprawiona uwaga".to_owned(),
        }],
        &Default::default(),
    )
    .expect("edit annotation");
    let read2 = read_annotations(&edited, &Default::default());
    assert_eq!(read2.len(), 1);
    assert_eq!(read2[0].text, "Poprawiona uwaga");
}
