//! Unit tests for pure attachment helpers, EXIF orientations, record upgrades, OCR language
//! resolution, PDF/OCR highlight search, page LRU cache, cache pruning, and settings copy.
//!
//! Mirrors `tst_attachmentindexer::helpers`, `orientations` (all 8 EXIF orientations), and
//! `olderRecordsUpgraded`, plus unit coverage of the supporting pure modules.

use std::collections::HashSet;

use brulion_app_attachments::settings;
use brulion_app_attachments::*;
use brulion_attachments::{
    DocumentPicture, DocumentText, Kind, Page, PageSource, Record, Word, ocr_char_boxes,
};
use brulion_qt::geom::{Rect, Size};

#[test]
fn helpers_searchable_attachments_and_sizing() {
    // tst_attachmentindexer::helpers — exact path rows.
    assert!(is_searchable_attachment("a/b.pdf"));
    assert!(is_searchable_attachment("Zdjęcie.JPG"));
    assert!(is_searchable_attachment("x.webp"));
    assert!(is_searchable_attachment("umowy/Umowa.docx"));
    assert!(is_searchable_attachment("Wykład.PPTX"));
    assert!(is_searchable_attachment("opis.odt"));
    assert!(is_searchable_attachment("książka.epub"));
    assert!(!is_searchable_attachment("makro.docm"));
    assert!(is_searchable_attachment("stare.doc"));
    assert!(is_searchable_attachment("Wykład.PPT"));
    assert!(!is_searchable_attachment("szablon.dot"));
    assert!(!is_searchable_attachment(".trash/Umowa.docx"));
    assert!(!is_searchable_attachment(
        "Umowa.sync-conflict-20260101-120000-ABCDEFG.docx"
    ));
    assert!(!is_searchable_attachment("rysunek.svg"));
    assert!(!is_searchable_attachment("anim.gif"));
    assert!(!is_searchable_attachment("Notatka.md"));
    assert!(!is_searchable_attachment(".trash/stary.pdf"));
    assert!(!is_searchable_attachment(
        "wykład.sync-conflict-20260101-120000-ABCDEFG.pdf"
    ));

    // ~300 dpi, long side within 1000..=4200.
    let a4 = ocr_page_pixels(Size::new(595.28, 841.89));
    assert!(
        (a4.width - 2480).abs() <= 1 && (a4.height - 3508).abs() <= 1,
        "{}×{}",
        a4.width,
        a4.height
    );
    let poster = ocr_page_pixels(Size::new(5000.0, 3000.0));
    assert_eq!(poster.width.max(poster.height), 4200);
    let tiny = ocr_page_pixels(Size::new(50.0, 30.0));
    assert_eq!(tiny.width.max(tiny.height), 1000);
    assert!(ocr_page_pixels(Size::default()).is_empty());
    assert!(ocr_page_pixels(Size::new(f64::NAN, 100.0)).is_empty());
    assert!(ocr_page_pixels(Size::new(f64::INFINITY, 100.0)).is_empty());

    // Document page pictures: that page's only, capped at MAX_PICTURES_PER_PAGE.
    let mut text = DocumentText {
        pictures: vec![
            DocumentPicture {
                page: 1,
                entry: "a.png".to_owned(),
            },
            DocumentPicture {
                page: 2,
                entry: "b.png".to_owned(),
            },
            DocumentPicture {
                page: 1,
                entry: "c.png".to_owned(),
            },
        ],
        ..DocumentText::default()
    };
    assert_eq!(pictures_on(&text, 1), vec!["a.png", "c.png"]);
    assert!(pictures_on(&text, 3).is_empty());
    for i in 0..MAX_PICTURES_PER_PAGE + 5 {
        text.pictures.push(DocumentPicture {
            page: 3,
            entry: format!("p{i}.png"),
        });
    }
    let page3 = pictures_on(&text, 3);
    assert_eq!(page3.len(), MAX_PICTURES_PER_PAGE);
    assert_eq!(
        page3.last().map(String::as_str),
        Some(format!("p{}.png", MAX_PICTURES_PER_PAGE - 1).as_str())
    );

    // documentPageFromOcr: own text + picture texts separated by blank lines; nothing read -> OcrFailed.
    let page = document_page_from_ocr(
        " Wstęp \n",
        &["tablica".to_owned(), "żółw".to_owned()],
        true,
        "pol",
    );
    assert_eq!(page.text, "Wstęp\n\ntablica\n\nżółw");
    assert_eq!(page.source, PageSource::Ocr);
    assert_eq!(page.ocr_languages, "pol");
    assert!(page.words.is_empty());
    assert_eq!(
        document_page_from_ocr("", &["tylko obraz".to_owned()], true, "pol").text,
        "tylko obraz"
    );
    let failed = document_page_from_ocr("Wstęp", &[], false, "pol");
    assert_eq!(failed.source, PageSource::OcrFailed);
    assert_eq!(failed.text, "Wstęp");
}

#[test]
fn exif_orientations_all_eight() {
    // tst_attachmentindexer::orientations: a 5×3 grid with a red cell at (x=1, y=0) stored under
    // EXIF orientation 1..=8 and projected onto the shown upright image.
    let raw_box = Rect::new(1.0 / 5.0, 0.0, 1.0 / 5.0, 1.0 / 3.0);
    let cases: [(u8, ImageTransformation, usize, usize, usize, usize); 8] = [
        (1, ImageTransformation::NONE, 5, 3, 1, 0),
        (2, ImageTransformation::MIRROR, 5, 3, 3, 0),
        (3, ImageTransformation::ROTATE_180, 5, 3, 3, 2),
        (4, ImageTransformation::FLIP, 5, 3, 1, 2),
        (5, ImageTransformation::FLIP_AND_ROTATE_90, 3, 5, 0, 1),
        (6, ImageTransformation::ROTATE_90, 3, 5, 2, 1),
        (7, ImageTransformation::MIRROR_AND_ROTATE_90, 3, 5, 2, 3),
        (8, ImageTransformation::ROTATE_270, 3, 5, 0, 3),
    ];
    for (exif, expected_flag, cols, rows, red_x, red_y) in cases {
        let t = ImageTransformation::from_exif(exif);
        assert_eq!(t, expected_flag, "EXIF {exif}");
        assert_eq!(t == ImageTransformation::NONE, exif == 1);
        let box_ = oriented_box(raw_box, t);
        let expected = Rect::new(
            red_x as f64 / cols as f64,
            red_y as f64 / rows as f64,
            1.0 / cols as f64,
            1.0 / rows as f64,
        );
        assert!(
            (box_.left() - expected.left()).abs() < 1e-9
                && (box_.top() - expected.top()).abs() < 1e-9
                && (box_.width() - expected.width()).abs() < 1e-9
                && (box_.height() - expected.height()).abs() < 1e-9,
            "EXIF {exif}: got {box_:?} expected {expected:?}"
        );
    }
}

#[test]
fn older_records_upgraded() {
    // tst_attachmentindexer::olderRecordsUpgraded — every row.
    let word = Word {
        start: 0,
        length: 4,
        bounds: Rect::new(0.1, 0.2, 0.3, 0.1),
    };
    let picture = Record {
        kind: Kind::Picture,
        extractor: 1,
        page_count: 1,
        pages: vec![Page {
            source: PageSource::Ocr,
            text: "łąka".to_owned(),
            ocr_languages: "pol".to_owned(),
            words: vec![word],
        }],
        ..Record::default()
    };
    let quarter = ImageTransformation::ROTATE_90;
    let upgraded = upgraded_record(picture.clone(), quarter);
    assert_eq!(upgraded.extractor, EXTRACTOR_VERSION);
    assert_eq!(upgraded.pages[0].text, "łąka");
    assert_eq!(
        upgraded.pages[0].words[0].bounds,
        oriented_box(word.bounds, quarter)
    );
    assert_ne!(upgraded.pages[0].words[0].bounds, word.bounds);

    let mut pdf = picture;
    pdf.kind = Kind::Pdf;
    let pdf_upgraded = upgraded_record(pdf.clone(), quarter);
    assert_eq!(pdf_upgraded.extractor, EXTRACTOR_VERSION);
    assert_eq!(pdf_upgraded.pages, pdf.pages);
    assert_eq!(upgraded_record(upgraded.clone(), quarter), upgraded);

    let mut document = pdf.clone();
    document.kind = Kind::Docx;
    document.extractor = 2;
    assert_eq!(
        upgraded_record(document.clone(), ImageTransformation::NONE).extractor,
        2
    );
    document.extractor = 1;
    assert_eq!(
        upgraded_record(document, ImageTransformation::NONE).extractor,
        2
    );

    pdf.extractor = 2;
    let pdf_v2 = upgraded_record(pdf.clone(), quarter);
    assert_eq!(pdf_v2.extractor, EXTRACTOR_VERSION);
    assert_eq!(pdf_v2.pages, pdf.pages);
}

#[test]
fn ocr_language_resolution_and_names() {
    assert_eq!(tesseract_code("pl"), "pol");
    assert_eq!(tesseract_code("pl_PL"), "pol");
    assert_eq!(tesseract_code("pt-BR"), "por");
    assert_eq!(tesseract_code("EN"), "eng");
    assert_eq!(tesseract_code("xx"), "");

    let installed: Vec<String> = ["deu", "eng", "pol"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(ocr_languages_for("auto", "pl", &installed), "pol+eng");
    assert_eq!(ocr_languages_for("", "en", &installed), "eng");
    assert_eq!(
        ocr_languages_for("de, pol + pol", "en", &installed),
        "deu+pol"
    );
    assert_eq!(ocr_languages_for("fra", "pl", &installed), "");
    assert_eq!(ocr_languages_for("auto", "ja", &["deu".to_owned()]), "deu");

    assert_eq!(
        tessdata_languages(&[
            "pol.traineddata".to_owned(),
            "osd.traineddata".to_owned(),
            "equ.traineddata".to_owned(),
            "eng.traineddata".to_owned(),
            "a.traineddata".to_owned(),
            "bad name.traineddata".to_owned(),
            "readme.txt".to_owned(),
        ]),
        vec!["eng", "pol"]
    );

    assert!(tesseract_library_candidates("none", "/nix/lib.so", false, &[]).is_empty());
    assert_eq!(
        tesseract_library_candidates("", "/nix/libtesseract.so.5", false, &[]),
        vec![
            "/nix/libtesseract.so.5",
            "libtesseract.so.5",
            "libtesseract.so.4"
        ]
    );
    let dirs = tessdata_candidates(
        "/user/tess",
        &["/env/tess/".to_owned()],
        &[],
        "/opt/lib",
        false,
    );
    assert_eq!(dirs[0], "/user/tess");
    assert_eq!(dirs[1], "/env/tess");
    assert_eq!(dirs[2], "/opt/share/tessdata");

    assert_eq!(language_names("pol+eng"), "Polski, English");
    assert_eq!(language_names("deu, chi_sim xyz"), "Deutsch, 中文, xyz");
}

#[test]
fn pdf_search_and_highlight_rects() {
    let text = "Zażółć\u{00AD} gęślą\n  jaźń i żółw";
    let hits = find_pdf_text(text, "zazolc gesla jazn", 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].start, 0);
    assert_eq!(
        pdf_match_spellings(text, &hits, 16),
        vec!["Zażółć\u{00AD} gęślą\n  jaźń"]
    );

    // OCR page with two words on one line and one on a second line.
    let result = OcrResult {
        ok: true,
        cancelled: false,
        error: String::new(),
        words: vec![
            OcrWord {
                text: "Żółw".to_owned(),
                bounds: OcrBox::new(100, 500, 120, 40),
                line: 0,
                block: 0,
                confidence: 95.0,
            },
            OcrWord {
                text: "powoli".to_owned(),
                bounds: OcrBox::new(240, 502, 160, 40),
                line: 0,
                block: 0,
                confidence: 94.0,
            },
            OcrWord {
                text: "idzie".to_owned(),
                bounds: OcrBox::new(100, 620, 100, 40),
                line: 1,
                block: 0,
                confidence: 92.0,
            },
        ],
    };
    let page = page_from_ocr(&result, PixelSize::new(1000, 1000), "pol+eng");
    assert_eq!(page.source, PageSource::Ocr);
    assert_eq!(page.text, "Żółw powoli\nidzie");

    // Phrase spanning two lines produces two merged line rectangles.
    let rects = match_rects_on_page(&page, "zolw powoli idzie");
    assert_eq!(rects.len(), 2);
    assert!((rects[0].x - 0.1).abs() < 1e-6);
    assert!((rects[0].width - 0.3).abs() < 1e-6);
    assert!((rects[1].y - 0.62).abs() < 1e-6);

    // Words appearing out of order fall back to word-by-word matching.
    let fallback = match_rects_on_page(&page, "idzie zolw");
    assert_eq!(fallback.len(), 2);

    // Absent query yields empty highlights.
    assert!(match_rects_on_page(&page, "nieobecne").is_empty());

    // Direct ocr_char_boxes length matches UTF-16 code units.
    assert_eq!(
        ocr_char_boxes(&page).len(),
        brulion_util::strings::utf16_len(&page.text)
    );
}

#[test]
fn own_words_and_cache_helpers() {
    let before = Page {
        source: PageSource::NeedsOcr,
        text: "  Strona 12  ".to_owned(),
        ..Page::default()
    };
    let ocr = Page {
        source: PageSource::Ocr,
        text: "Całka oznaczona".to_owned(),
        ocr_languages: "pol".to_owned(),
        words: Vec::new(),
    };
    let merged = with_own_words(ocr.clone(), &before);
    assert_eq!(merged.text, "Całka oznaczona\n\nStrona 12");
    // Already present (case/diacritic insensitive) is not duplicated.
    let already = Page {
        source: PageSource::Ocr,
        text: "STRONA 12 — Całka".to_owned(),
        ocr_languages: "pol".to_owned(),
        words: Vec::new(),
    };
    assert_eq!(with_own_words(already.clone(), &before).text, already.text);

    assert_eq!(format_cache_size(0, "en"), "0 bytes");
    assert_eq!(format_cache_size(1536, "en"), "1.5 kB");
    assert_eq!(format_cache_size(1536, "pl"), "1,5 kB");
    assert_eq!(
        format_cache_size(12 * 1024 * 1024 + 512 * 1024, "de"),
        "12,5 MB"
    );

    assert_eq!(ocr_picture_target_size(PixelSize::new(1000, 800)), None);
    let scaled = ocr_picture_target_size(PixelSize::new(8400, 4200)).unwrap();
    assert_eq!(scaled, PixelSize::new(4200, 2100));
    assert_eq!(
        ocr_upscaled_size(PixelSize::new(800, 600)),
        PixelSize::new(1600, 1200)
    );
    assert_eq!(
        ocr_upscaled_size(PixelSize::new(1600, 1200)),
        PixelSize::new(1600, 1200)
    );
}

#[test]
fn page_cache_lru_and_pruning_plan() {
    let mut cache = PageCache::new(3);
    let p = |t: &str| Page {
        source: PageSource::TextLayer,
        text: t.to_owned(),
        ..Page::default()
    };
    cache.insert("a.pdf".to_owned(), 1, p("one"));
    cache.insert("a.pdf".to_owned(), 2, p("two"));
    cache.insert("b.pdf".to_owned(), 1, p("three"));
    assert_eq!(cache.total_cost(), 3);
    // Touch a.pdf page 1 so a.pdf page 2 becomes LRU.
    assert_eq!(cache.get("a.pdf", 1).unwrap().text, "one");
    cache.insert("c.pdf".to_owned(), 1, p("four"));
    assert!(cache.get("a.pdf", 2).is_none());
    assert!(cache.get("a.pdf", 1).is_some());
    assert!(cache.get("c.pdf", 1).is_some());
    // Oversized page is rejected and removes any previous entry for the same key.
    let huge = Page {
        source: PageSource::TextLayer,
        text: "x".repeat(4096 * 4),
        ..Page::default()
    };
    cache.insert("a.pdf".to_owned(), 1, huge);
    assert!(cache.get("a.pdf", 1).is_none());
    cache.remove_path("c.pdf");
    assert!(cache.get("c.pdf", 1).is_none());

    let records = vec![
        CacheFileInfo {
            name: "old-used.bat".to_owned(),
            size: 100,
            modified_ms: 1,
        },
        CacheFileInfo {
            name: "old-unused.bat".to_owned(),
            size: 100,
            modified_ms: 2,
        },
        CacheFileInfo {
            name: "mid-unused.bat".to_owned(),
            size: 100,
            modified_ms: 3,
        },
        CacheFileInfo {
            name: "new-unused.bat".to_owned(),
            size: 100,
            modified_ms: 4,
        },
    ];
    let used: HashSet<String> = ["old-used.bat".to_owned()].into_iter().collect();
    assert_eq!(
        select_records_to_prune(&records, &used, 250),
        vec!["old-unused.bat", "mid-unused.bat"]
    );
}

#[test]
fn settings_language_toggles_and_copy() {
    assert!(settings::chosen_languages("auto").is_empty());
    assert_eq!(settings::chosen_languages("pol+eng"), vec!["pol", "eng"]);
    assert_eq!(
        settings::ticked_languages("auto", "pol+eng"),
        vec!["pol", "eng"]
    );

    // Turning off "eng" from "auto" (currently "pol+eng") leaves manual "pol".
    assert_eq!(
        settings::toggle_language("auto", "pol+eng", "eng", false),
        "pol"
    );
    // Turning off the last language falls back to "auto".
    assert_eq!(
        settings::toggle_language("pol", "pol", "pol", false),
        "auto"
    );
    // Adding a language deduplicates and appends.
    assert_eq!(
        settings::toggle_language("pol", "pol", "deu", true),
        "pol+deu"
    );
    assert_eq!(
        settings::toggle_language("pol+deu", "pol+deu", "pol", true),
        "deu+pol"
    );

    assert!(settings::unavailable_text("probing", false, "").contains("Looking for"));
    assert!(settings::unavailable_text("noLibrary", true, "").contains("UB Mannheim"));
    assert!(settings::unavailable_text("noLibrary", false, "").contains("tesseract-ocr-pol"));
    assert!(settings::unavailable_text("noLanguages", false, "/tmp/tess").contains("/tmp/tess"));
    assert!(settings::unavailable_text("unsupported", false, "").contains("Android"));
    assert!(settings::unavailable_text("", false, "").is_empty());

    assert!(settings::languages_text("auto", "pol+eng").contains("Polski, English"));
    assert!(settings::languages_text("pol", "pol").contains("Now Polski."));
    assert!(settings::languages_text("fra", "").contains("None of the chosen"));
    assert!(settings::search_text(true, true).contains("PDFs, page by page"));
    assert!(settings::search_text(false, true).contains("PDFs are not read"));
    assert!(settings::search_text(false, false).starts_with("PDFs are not read"));
    assert!(settings::cache_text("12,5 MB").contains("12,5 MB"));
    assert!(settings::clear_confirm_message(true).contains("recognized again"));
    assert!(!settings::clear_confirm_message(false).contains("recognized again"));
}
