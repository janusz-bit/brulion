//! Integration tests for [`AttachmentIndexer`] and [`AttachmentWorker`] over
//! [`FakeAttachmentHost`], porting every UI-free scenario of
//! `tests/app/attachments/tst_attachmentindexer.cpp`.

use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use brulion_app_attachments::settings;
use brulion_app_attachments::*;
use brulion_attachments::{
    DocumentLimits, DocumentPicture, DocumentStatus, DocumentText, Hit, Kind, Page, PageSource,
    Record, SCOPE_DOCUMENTS, SCOPE_PDF, SCOPE_PICTURES, Word, encode_record, hash_file,
    record_file_name,
};
use brulion_qt::geom::Rect;
use brulion_vault::{ChangeSource, ChangeType, VaultChange};

const CACHE_DIR: &str = "/cache/attachment-text";
const MANIFEST_FILE: &str = "/cache/attachment-text/notebooks/test.manifest";
const LECTURE: &str = "assets/Wykład – ćwiczenia.pdf";
const SCAN: &str = "assets/skan.pdf";
const BOARD: &str = "zdjęcia/tablica.png";

fn test_data(relative: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/data")
        .join(relative);
    std::fs::read(&path)
        .unwrap_or_else(|e| panic!("failed to read fixture {}: {e}", path.display()))
}

fn hit_for<'a>(hits: &'a [Hit], path: &str) -> Option<&'a Hit> {
    hits.iter().find(|h| h.path == path)
}

fn open_indexer(host: &Arc<FakeAttachmentHost>, ocr: bool) -> AttachmentIndexer {
    let mut indexer = AttachmentIndexer::new(Arc::clone(host) as Arc<dyn AttachmentHost>);
    indexer.set_ui_language("pl");
    indexer.set_ocr_enabled(ocr);
    indexer.attach(CACHE_DIR, MANIFEST_FILE);
    indexer.start(0);
    indexer.fire_start_timer();
    indexer
}

fn setup_standard_vault() -> Arc<FakeAttachmentHost> {
    let host = Arc::new(FakeAttachmentHost::new("/Notatki"));
    host.write_vault_file(LECTURE, b"pdf-lecture-bytes-v1".to_vec());
    host.set_pdf(
        LECTURE,
        FakePdf::Pages(vec![
            FakePdfPage {
                text: "Wykład 1: zażółć gęślą jaźń i rachunek różniczkowy".to_owned(),
                ..FakePdfPage::default()
            },
            FakePdfPage {
                text: String::new(), // < MinTextLayerLetters -> NeedsOcr
                rendered: Some(OcrImage {
                    size: PixelSize::new(1000, 1400),
                    bytes: b"lecture-slide-2".to_vec(),
                }),
                ..FakePdfPage::default()
            },
            FakePdfPage {
                text: "Strona 3: zielony żółw wędruje przez łąkę".to_owned(),
                ..FakePdfPage::default()
            },
        ]),
    );
    host.write_vault_file(SCAN, b"pdf-scan-bytes-v1".to_vec());
    host.set_pdf(
        SCAN,
        FakePdf::Pages(vec![FakePdfPage {
            text: String::new(),
            rendered: Some(OcrImage {
                size: PixelSize::new(1000, 1400),
                bytes: b"scan-page-1".to_vec(),
            }),
            ..FakePdfPage::default()
        }]),
    );
    host.write_vault_file(BOARD, b"png-board-bytes-v1".to_vec());
    host.register_ocr_image(
        b"png-board-bytes-v1".to_vec(),
        OcrImage {
            size: PixelSize::new(1000, 1000),
            bytes: b"board-image".to_vec(),
        },
    );
    host.write_vault_file(
        "Notatka.md",
        "# Notatka\n- żółw w notatce\n".as_bytes().to_vec(),
    );

    host.set_ocr_responder(Arc::new(|image, _dpi, _langs, _cancelled| {
        match image.bytes.as_slice() {
            b"board-image" => OcrResult {
                ok: true,
                cancelled: false,
                error: String::new(),
                words: vec![
                    OcrWord {
                        text: "Spotkanie".to_owned(),
                        bounds: OcrBox::new(100, 150, 220, 50),
                        line: 0,
                        block: 0,
                        confidence: 95.0,
                    },
                    OcrWord {
                        text: "żółw".to_owned(),
                        bounds: OcrBox::new(120, 520, 160, 50),
                        line: 1,
                        block: 1,
                        confidence: 94.0,
                    },
                    OcrWord {
                        text: "idzie".to_owned(),
                        bounds: OcrBox::new(300, 520, 140, 50),
                        line: 1,
                        block: 1,
                        confidence: 93.0,
                    },
                    OcrWord {
                        text: "powoli".to_owned(),
                        bounds: OcrBox::new(460, 520, 180, 50),
                        line: 1,
                        block: 1,
                        confidence: 92.0,
                    },
                ],
            },
            b"scan-page-1" => OcrResult {
                ok: true,
                cancelled: false,
                error: String::new(),
                words: vec![
                    OcrWord {
                        text: "całka".to_owned(),
                        bounds: OcrBox::new(80, 200, 140, 40),
                        line: 0,
                        block: 0,
                        confidence: 96.0,
                    },
                    OcrWord {
                        text: "oznaczona".to_owned(),
                        bounds: OcrBox::new(240, 200, 240, 40),
                        line: 0,
                        block: 0,
                        confidence: 95.0,
                    },
                ],
            },
            b"lecture-slide-2" => OcrResult {
                ok: true,
                cancelled: false,
                error: String::new(),
                words: vec![OcrWord {
                    text: "Slajd".to_owned(),
                    bounds: OcrBox::new(100, 100, 180, 50),
                    line: 0,
                    block: 0,
                    confidence: 90.0,
                }],
            },
            _ => OcrResult {
                ok: false,
                cancelled: false,
                error: "unknown image".to_owned(),
                words: Vec::new(),
            },
        }
    }));
    host
}

#[test]
fn documents_lifecycle_and_real_office_binaries() {
    // tst_attachmentindexer::documents — DOCX, PPTX, ODT, EPUB, real DOC & PPT from tests/data,
    // plus damaged, encrypted, bomb-like, and over-limit files.
    let host = Arc::new(FakeAttachmentHost::new("/Notatki"));
    let cache = "/cache/doc-test";
    let manifest = "/cache/doc-test/notebooks/doc.manifest";

    let contract = "Dokumenty/Umowa o dzieło.docx";
    let slides = "Wykłady/Algebra.pptx";
    let text_doc = "Dokumenty/Opis.odt";
    let book = "Książki/Powieść.epub";
    let broken = "Dokumenty/Zepsuty.docx";
    let locked = "Dokumenty/Szyfrowany.docx";
    let bomb = "Dokumenty/Bomba.docx";
    let huge = "Dokumenty/Ogromny.docx";
    let old_word = "Dokumenty/Sprawozdanie 2003.doc";
    let old_slides = "Wykłady/Stare slajdy.ppt";

    let contract_bytes = b"fake-docx-contract".to_vec();
    host.register_document(
        contract_bytes.clone(),
        DocumentText {
            status: DocumentStatus::Ok,
            pages: vec!["Umowa o dzieło: żółw zielony przechodzi przez łąkę".to_owned()],
            truncated: false,
            pictures: Vec::new(),
        },
    );
    host.write_vault_file(contract, contract_bytes);

    let slides_bytes = b"fake-pptx-slides".to_vec();
    host.register_document(
        slides_bytes.clone(),
        DocumentText {
            status: DocumentStatus::Ok,
            pages: vec![
                "Wstęp do algebry".to_owned(),
                "Macierze, wyznaczniki i gęślą jaźń".to_owned(),
            ],
            truncated: false,
            pictures: Vec::new(),
        },
    );
    host.write_vault_file(slides, slides_bytes);

    let odt_bytes = b"fake-odt".to_vec();
    host.register_document(
        odt_bytes.clone(),
        DocumentText {
            status: DocumentStatus::Ok,
            pages: vec!["Opis łódki wąskiej".to_owned()],
            truncated: false,
            pictures: Vec::new(),
        },
    );
    host.write_vault_file(text_doc, odt_bytes);

    let epub_bytes = b"fake-epub".to_vec();
    host.register_document(
        epub_bytes.clone(),
        DocumentText {
            status: DocumentStatus::Ok,
            pages: vec!["Pewien wąż spotkał jeża".to_owned()],
            truncated: false,
            pictures: Vec::new(),
        },
    );
    host.write_vault_file(book, epub_bytes);

    // Real Word & PowerPoint binary fixtures parsed directly by brulion-attachments!
    host.write_vault_file(old_word, test_data("office/stary.doc"));
    host.write_vault_file(old_slides, test_data("office/slajdy.ppt"));

    // Damaged, encrypted, bomb-like, over-limit.
    host.write_vault_file(
        broken,
        "to nie jest archiwum ZIP, tylko tekst z ąęś"
            .as_bytes()
            .to_vec(),
    );
    let locked_bytes = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1locked".to_vec();
    host.register_document(
        locked_bytes.clone(),
        DocumentText {
            status: DocumentStatus::Locked,
            ..DocumentText::default()
        },
    );
    host.write_vault_file(locked, locked_bytes);

    let bomb_bytes = b"fake-zip-bomb".to_vec();
    host.register_document(
        bomb_bytes.clone(),
        DocumentText {
            status: DocumentStatus::Unreadable,
            ..DocumentText::default()
        },
    );
    host.write_vault_file(bomb, bomb_bytes);

    host.write_sparse_vault_file(
        huge,
        b"ukryty zolw".to_vec(),
        DocumentLimits::default().max_file_bytes as i64 + 1000,
    );

    let open = || {
        let mut idx = AttachmentIndexer::new(Arc::clone(&host) as Arc<dyn AttachmentHost>);
        idx.set_ui_language("pl");
        idx.attach(cache, manifest);
        idx.start(0);
        idx.fire_start_timer();
        idx
    };

    let mut indexer = open();
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert!(indexer.idle());
    assert_eq!(indexer.state_str(), "idle");
    assert_eq!(indexer.indexed_files(), 10);

    // Polish search, diacritics optional.
    let hits = indexer.search_all("zolw lake", 10);
    let c_hit = hit_for(&hits, contract).expect("contract hit");
    assert_eq!(c_hit.kind, Kind::Docx);
    assert_eq!(c_hit.page, 1);
    assert_eq!(c_hit.page_count, 1);
    assert!(!c_hit.ocr && !c_hit.name_only);
    assert!(c_hit.excerpt.contains("żółw zielony"), "{}", c_hit.excerpt);
    assert!(!c_hit.find.is_empty());

    let hits = indexer.search_all("gesla jazn", 10);
    let s_hit = hit_for(&hits, slides).expect("slides hit");
    assert_eq!(s_hit.kind, Kind::Pptx);
    assert_eq!(s_hit.page, 2);
    assert_eq!(s_hit.page_count, 2);
    assert!(s_hit.excerpt.contains("Macierze"));

    assert_eq!(
        hit_for(&indexer.search_all("lodki", 10), text_doc)
            .unwrap()
            .kind,
        Kind::Odt
    );
    assert_eq!(
        hit_for(&indexer.search_all("jeza waz", 10), book)
            .unwrap()
            .kind,
        Kind::Epub
    );

    let old_word_hits = indexer.search_all("sprawozdanie roczne", 10);
    let ow = hit_for(&old_word_hits, old_word).expect("old Word hit");
    assert_eq!(ow.kind, Kind::Doc);
    assert!(hit_for(&indexer.search_all("przypisu o wezu", 10), old_word).is_some());

    let old_slide_hits = indexer.search_all("wyznaczniki", 10);
    let os = hit_for(&old_slide_hits, old_slides).expect("old PPT hit");
    assert_eq!(os.kind, Kind::Ppt);
    assert_eq!(os.page, 2);
    assert_eq!(os.page_count, 3);

    // Scopes.
    assert!(hit_for(&indexer.search("zolw", 10, SCOPE_DOCUMENTS), contract).is_some());
    assert!(hit_for(&indexer.search("zolw", 10, SCOPE_PDF), contract).is_none());
    assert!(hit_for(&indexer.search("zolw", 10, SCOPE_PICTURES), contract).is_none());

    // Cached page.
    let page = indexer.page(slides, 2).expect("slide 2 cached");
    assert_eq!(page.source, PageSource::TextLayer);
    assert!(page.text.contains("wyznaczniki"));

    // Damaged, locked, bomb, huge: name-only.
    for (path, name) in [
        (broken, "Zepsuty"),
        (locked, "Szyfrowany"),
        (bomb, "Bomba"),
        (huge, "Ogromny"),
    ] {
        let found = indexer.search_all(name, 10);
        let h = hit_for(&found, path).unwrap_or_else(|| panic!("missing name hit for {path}"));
        assert!(h.name_only, "{path}");
    }
    assert!(hit_for(&indexer.search_all("ukryty", 10), huge).is_none());
    assert!(hit_for(&indexer.search_all("aaaaaaaa", 10), bomb).is_none());

    // Records kept after indexer drops and manifest saved.
    let before = host.record_timestamps(cache);
    assert!(before.len() >= 5);
    drop(indexer);
    assert!(host.cache_file_exists(manifest));

    // Restart: nothing written again.
    host.advance_cache_clock_ms(100);
    let mut indexer = open();
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert!(hit_for(&indexer.search_all("zolw", 10), contract).is_some());
    assert_eq!(host.record_timestamps(cache), before);

    // Rename: text follows unread.
    let moved = "Dokumenty/Umowa (stara).docx";
    let change = host.rename_vault_file(contract, moved).unwrap();
    indexer.on_vault_changed(&[change]);
    assert!(hit_for(&indexer.search_all("zolw", 10), moved).is_some());
    assert!(hit_for(&indexer.search_all("zolw", 10), contract).is_none());
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert_eq!(host.record_timestamps(cache), before);

    // Modified: re-extracted.
    let updated_bytes = b"fake-docx-aneks".to_vec();
    host.register_document(
        updated_bytes.clone(),
        DocumentText {
            status: DocumentStatus::Ok,
            pages: vec!["Aneks: kowalska jaźń i wąż".to_owned()],
            truncated: false,
            pictures: Vec::new(),
        },
    );
    let change = host.write_vault_file(moved, updated_bytes);
    indexer.on_vault_changed(&[change]);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert!(hit_for(&indexer.search_all("kowalska", 10), moved).is_some());
    assert!(hit_for(&indexer.search_all("zolw", 10), moved).is_none());

    // Removed: gone.
    let change = host.remove_vault_file(moved).unwrap();
    indexer.on_vault_changed(&[change]);
    assert!(!indexer.index().contains(moved));

    // Turned off / on.
    indexer.set_enabled(false);
    assert!(indexer.search_all("algebry", 10).is_empty());
    indexer.set_enabled(true);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert!(hit_for(&indexer.search_all("algebry", 10), slides).is_some());
    assert!(indexer.document_text_available());
}

#[test]
fn text_layer_restart_changes_and_turned_off() {
    // tst_attachmentindexer::{textLayer, reusedAfterRestart, followsChanges, turnedOff}.
    let host = setup_standard_vault();
    let mut indexer = open_indexer(&host, false);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert!(indexer.idle());
    assert_eq!(indexer.state_str(), "idle");
    // No PDF reader kept open once read.
    assert_eq!(host.open_pdf_leases(), 0);
    assert!(
        host.pdf_forget_calls()
            .contains(&host.vault_absolute_path(LECTURE))
    );

    // Page 3 of lecture, diacritics optional.
    let hits = indexer.search_all("zolw", 10);
    let lecture = hit_for(&hits, LECTURE).expect("lecture hit");
    assert_eq!(lecture.kind, Kind::Pdf);
    assert_eq!(lecture.page, 3);
    assert_eq!(lecture.page_count, 3);
    assert!(lecture.excerpt.contains("żółw"));
    assert_eq!(lecture.find, "żółw");
    assert!(!lecture.ocr);

    // Phrase on page 1.
    let hits = indexer.search_all("gesla jazn", 10);
    assert_eq!(hit_for(&hits, LECTURE).unwrap().page, 1);

    // Scan and picture: name-only while OCR is off.
    assert!(hit_for(&indexer.search_all("calka", 10), SCAN).is_none());
    assert!(
        hit_for(&indexer.search_all("tablica", 10), BOARD)
            .unwrap()
            .name_only
    );
    assert!(hit_for(&indexer.search_all("skan", 10), SCAN).is_some());

    // Scope filtering.
    assert!(hit_for(&indexer.search("zolw", 10, SCOPE_PICTURES), LECTURE).is_none());
    assert_eq!(indexer.indexed_files(), 3);
    assert_eq!(indexer.indexed_pages(), 2);

    // Cached pages.
    assert_eq!(
        indexer.page(LECTURE, 3).unwrap().source,
        PageSource::TextLayer
    );
    assert_eq!(
        indexer.page(LECTURE, 2).unwrap().source,
        PageSource::NeedsOcr
    );
    // Two PDF records written (board was name-only with OCR off).
    let before = host.record_timestamps(CACHE_DIR);
    assert_eq!(before.len(), 2);
    drop(indexer);
    assert!(host.cache_file_exists(MANIFEST_FILE));

    // reusedAfterRestart: cache reused with no rewrites.
    host.advance_cache_clock_ms(100);
    let mut indexer = open_indexer(&host, false);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert!(hit_for(&indexer.search_all("zolw", 10), LECTURE).is_some());
    assert_eq!(host.record_timestamps(CACHE_DIR), before);

    // followsChanges: rename -> modify -> remove -> restore.
    let _ = indexer.take_events();
    let moved = "Archiwum/Wykład 3.pdf";
    let rename = host.rename_vault_file(LECTURE, moved).unwrap();
    indexer.on_vault_changed(&[rename]);
    assert!(hit_for(&indexer.search_all("zolw", 10), moved).is_some());
    assert!(hit_for(&indexer.search_all("zolw", 10), LECTURE).is_none());
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert_eq!(host.record_timestamps(CACHE_DIR), before);
    indexer.fire_content_timer();
    assert!(
        indexer
            .take_events()
            .contains(&IndexerEvent::ContentChanged)
    );

    // Overwrite moved with scan content.
    host.set_pdf(
        moved,
        FakePdf::Pages(vec![FakePdfPage {
            text: String::new(),
            ..FakePdfPage::default()
        }]),
    );
    let modify = host.write_vault_file(moved, b"pdf-scan-bytes-v1".to_vec());
    indexer.on_vault_changed(&[modify]);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert!(hit_for(&indexer.search_all("zolw", 10), moved).is_none());

    // Delete moved.
    let remove = host.remove_vault_file(moved).unwrap();
    indexer.on_vault_changed(&[remove]);
    assert!(!indexer.index().contains(moved));

    // Turned off -> off state, empty results; turned back on -> finds board.
    indexer.set_enabled(false);
    assert_eq!(indexer.state_str(), "off");
    assert!(indexer.search_all("tablica", 10).is_empty());
    assert_eq!(indexer.indexed_files(), 0);
    indexer.set_enabled(true);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert!(hit_for(&indexer.search_all("tablica", 10), BOARD).is_some());
}

#[test]
fn ocr_library_looked_for_only_when_asked() {
    // tst_attachmentindexer::ocrLibraryLookedForWhenAsked.
    let host = setup_standard_vault();
    let mut indexer = open_indexer(&host, false);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert!(!indexer.engine_asked());
    assert!(!indexer.state_str().is_empty());
    assert!(!indexer.engine_asked());

    let _ = indexer.take_events();
    assert_eq!(indexer.ocr_unavailable_reason(), "probing");
    assert!(indexer.engine_asked());
    assert!(!indexer.ocr_available());
    let events = indexer.take_events();
    assert_eq!(
        events
            .iter()
            .filter(|e| **e == IndexerEvent::ProbeOcrEngine)
            .count(),
        1
    );

    indexer.complete_probe();
    let events = indexer.take_events();
    assert_eq!(
        events
            .iter()
            .filter(|e| **e == IndexerEvent::EngineChanged)
            .count(),
        1
    );
    assert!(indexer.ocr_available());
    assert!(indexer.ocr_unavailable_reason().is_empty());

    // Turning OCR on asks immediately too.
    let mut other = AttachmentIndexer::new(Arc::clone(&host) as Arc<dyn AttachmentHost>);
    assert!(!other.engine_asked());
    other.set_ocr_enabled(true);
    assert!(other.engine_asked());
    assert!(other.take_events().contains(&IndexerEvent::ProbeOcrEngine));

    // A build without OCR backend knows immediately without probing.
    let no_ocr_host = Arc::new(FakeAttachmentHost::new("/NoOcr"));
    no_ocr_host.set_ocr_backend("none", "unsupported");
    let no_ocr = AttachmentIndexer::new(no_ocr_host);
    assert!(no_ocr.engine_asked());
    assert!(!no_ocr.ocr_available());
    assert_eq!(no_ocr.ocr_unavailable_reason(), "unsupported");
    assert!(no_ocr.take_events().is_empty());
}

#[test]
fn ocr_pause_highlights_lookup_language_switch_and_restart() {
    // tst_attachmentindexer::ocr.
    let host = setup_standard_vault();
    let mut indexer = open_indexer(&host, false);
    indexer.complete_probe();
    assert!(indexer.ocr_available());
    assert_eq!(indexer.ocr_languages(), "pol+eng");
    assert!(
        indexer
            .ocr_installed_languages()
            .contains(&"pol".to_owned())
    );
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);

    // Paused first: nothing is recognized.
    indexer.set_paused(true);
    assert_eq!(indexer.state_str(), "paused");
    indexer.set_ocr_enabled(true);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Waiting);
    assert_eq!(indexer.pages_recognized(), 0);
    assert!(hit_for(&indexer.search_all("tablica zolw", 10), BOARD).is_none_or(|h| h.name_only));

    // Resume: OCR runs to completion.
    indexer.set_paused(false);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);

    // Whiteboard recognized with highlights in normalized coordinates.
    let hits = indexer.search_all("powoli", 10);
    let board = hit_for(&hits, BOARD).expect("board hit");
    assert!(board.ocr);
    assert_eq!(board.kind, Kind::Picture);
    assert!(board.excerpt.contains("powoli"));
    let rects = indexer.match_rects(BOARD, 1, "zolw");
    assert!(!rects.is_empty());
    assert!(rects[0].x >= 0.0 && rects[0].y > 0.4 && rects[0].width > 0.05);
    assert!(indexer.recognized_text(BOARD, 1).contains("Spotkanie"));
    assert!(indexer.match_rects(BOARD, 1, "nieobecne").is_empty());

    // Scanned PDF page & PDF viewer lookup (exact size/mtime + weak lifetime).
    let hits = indexer.search_all("calka oznaczona", 10);
    let scan = hit_for(&hits, SCAN).expect("scan hit");
    assert!(scan.ocr);
    assert_eq!(scan.page, 1);
    let st = host.vault_stat(SCAN).unwrap();
    let abs_scan = host.vault_absolute_path(SCAN);
    let page = indexer
        .page_of_file(&abs_scan, st.size, st.mtime, 1)
        .expect("page_of_file");
    assert_eq!(page.source, PageSource::Ocr);
    assert!(brulion_text::fold_key(&page.text).contains("calka"));
    assert!(
        indexer
            .page_of_file(&abs_scan, st.size, st.mtime + 1, 1)
            .is_none()
    );
    let lookup = indexer.page_lookup();
    assert!(
        lookup
            .page_of_file(&abs_scan, st.size, st.mtime, 1)
            .is_some()
    );

    // Lecture text pages stayed TextLayer; slide became Ocr.
    assert_eq!(
        indexer.page(LECTURE, 3).unwrap().source,
        PageSource::TextLayer
    );
    assert_eq!(indexer.page(LECTURE, 2).unwrap().source, PageSource::Ocr);

    // Change OCR language: only OCR pages are recognized again.
    indexer.set_ocr_languages_setting("pol");
    assert_eq!(indexer.ocr_languages(), "pol");
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert_eq!(indexer.page(BOARD, 1).unwrap().ocr_languages, "pol");

    // Restart: OCR text comes from the cache; weak lookup returns None after drop.
    let before = host.record_timestamps(CACHE_DIR);
    let ocr_calls_before = host.ocr_calls().len();
    drop(indexer);
    assert!(
        lookup
            .page_of_file(&abs_scan, st.size, st.mtime, 1)
            .is_none()
    );

    host.advance_cache_clock_ms(100);
    let mut again = open_indexer(&host, true);
    again.set_ocr_languages_setting("pol");
    again.complete_probe();
    assert_eq!(again.run_until_idle(), StepOutcome::Idle);
    assert!(hit_for(&again.search_all("powoli", 10), BOARD).is_some());
    assert_eq!(host.record_timestamps(CACHE_DIR), before);
    assert_eq!(host.ocr_calls().len(), ocr_calls_before);
}

#[test]
fn sideways_photo_and_v1_record_upgraded_with_real_exif_fixture() {
    // tst_attachmentindexer::{sidewaysPhoto, olderRecordOfSidewaysPhotoTurned} using real
    // tests/data/attachments/obrocone.jpg (EXIF orientation 6 = ROTATE_90).
    let host = setup_standard_vault();
    let mut indexer = open_indexer(&host, true);
    indexer.complete_probe();
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);

    // Sideways photo recognized upright -> wide box at top.
    let raw_photo = test_data("attachments/obrocone.jpg");
    assert_eq!(
        ImageTransformation::from_picture_bytes(&raw_photo),
        ImageTransformation::ROTATE_90
    );
    host.register_ocr_image(
        raw_photo.clone(),
        OcrImage {
            size: PixelSize::new(1000, 1400),
            bytes: b"upright-obrocone".to_vec(),
        },
    );
    host.set_ocr_responder(Arc::new(|image, _dpi, _langs, _cancelled| {
        if image.bytes == b"upright-obrocone" {
            OcrResult {
                ok: true,
                cancelled: false,
                error: String::new(),
                words: vec![
                    OcrWord {
                        text: "Notatki".to_owned(),
                        bounds: OcrBox::new(100, 120, 350, 70),
                        line: 0,
                        block: 0,
                        confidence: 95.0,
                    },
                    OcrWord {
                        text: "Pitagorasa".to_owned(),
                        bounds: OcrBox::new(100, 260, 420, 70),
                        line: 1,
                        block: 0,
                        confidence: 94.0,
                    },
                ],
            }
        } else {
            OcrResult::default()
        }
    }));

    let photo = "zdjęcia/obrocone.jpg";
    let c = host.write_vault_file(photo, raw_photo.clone());
    indexer.on_vault_changed(&[c]);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert!(hit_for(&indexer.search_all("pitagorasa", 10), photo).is_some());
    let rects = indexer.match_rects(photo, 1, "notatki");
    assert!(!rects.is_empty());
    assert!(rects[0].y < 0.3 && rects[0].width > rects[0].height);

    // olderRecordOfSidewaysPhotoTurned: v1 record on raw stored pixels upgraded without calling OCR.
    let mut old_bytes = raw_photo;
    old_bytes.push(b'\n');
    let mut cursor = Cursor::new(&old_bytes);
    let hash = hash_file(&mut cursor, &mut || false).unwrap();
    let stored = Rect::new(0.05, 0.6, 0.1, 0.3);
    let old_record = Record {
        kind: Kind::Picture,
        extractor: 1,
        page_count: 1,
        pages: vec![Page {
            source: PageSource::Ocr,
            text: "żółw stary".to_owned(),
            ocr_languages: indexer.ocr_languages(),
            words: vec![
                Word {
                    start: 0,
                    length: 4,
                    bounds: stored,
                },
                Word {
                    start: 5,
                    length: 5,
                    bounds: stored,
                },
            ],
        }],
        ..Record::default()
    };
    host.write_cache_file(
        &format!("{CACHE_DIR}/{}", record_file_name(&hash)),
        &encode_record(&old_record),
    );
    let ocr_calls_before = host.ocr_calls().len();
    let old_photo = "zdjęcia/stare obrócone.jpg";
    let c = host.write_vault_file(old_photo, old_bytes);
    indexer.on_vault_changed(&[c]);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert_eq!(host.ocr_calls().len(), ocr_calls_before);
    assert!(hit_for(&indexer.search_all("stary", 10), old_photo).is_some());
    let rects = indexer.match_rects(old_photo, 1, "żółw");
    assert_eq!(rects.len(), 1);
    let shown = oriented_box(stored, ImageTransformation::ROTATE_90);
    assert!((rects[0].bounds.left() - shown.left()).abs() < 0.02);
    assert!((rects[0].bounds.top() - shown.top()).abs() < 0.02);
    assert!((rects[0].bounds.right() - shown.right()).abs() < 0.02);
    assert!((rects[0].bounds.bottom() - shown.bottom()).abs() < 0.02);
    assert_eq!(indexer.recognized_text(old_photo, 1), "żółw stary");
}

#[test]
fn document_pictures_ocr_and_broken_pictures() {
    // tst_attachmentindexer::documentPictures.
    let host = setup_standard_vault();
    let mut indexer = open_indexer(&host, true);
    indexer.complete_probe();
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);

    let doc_path = "Dokumenty/Zebranie.docx";
    let doc_bytes = b"docx-with-board-picture".to_vec();
    let pic_bytes = b"png-board-bytes-v1".to_vec();
    host.register_document(
        doc_bytes.clone(),
        DocumentText {
            status: DocumentStatus::Ok,
            pages: vec!["Notatki z zebrania zarządu".to_owned()],
            truncated: false,
            pictures: vec![DocumentPicture {
                page: 1,
                entry: "word/media/tablica.png".to_owned(),
            }],
        },
    );
    host.register_document_picture(doc_bytes.clone(), "word/media/tablica.png", pic_bytes);
    let c = host.write_vault_file(doc_path, doc_bytes);
    indexer.on_vault_changed(&[c]);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);

    let hits = indexer.search_all("powoli", 10);
    let hit = hit_for(&hits, doc_path).expect("docx picture hit");
    assert_eq!(hit.kind, Kind::Docx);
    assert_eq!(hit.page, 1);
    assert!(!hit.ocr); // document hits are not labeled "recognized text"
    assert!(hit_for(&indexer.search_all("zebrania zarzadu", 10), doc_path).is_some());
    let page = indexer.page(doc_path, 1).unwrap();
    assert_eq!(page.source, PageSource::Ocr);
    assert!(page.text.starts_with("Notatki z zebrania zarządu\n\n"));

    // Language switch re-reads document picture and keeps own text.
    indexer.set_ocr_languages_setting("pol");
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    let page = indexer.page(doc_path, 1).unwrap();
    assert_eq!(page.ocr_languages, "pol");
    assert!(page.text.starts_with("Notatki z zebrania zarządu"));
    assert!(brulion_text::fold_key(&page.text).contains("powoli"));

    // Broken & missing pictures: OcrFailed, own text kept.
    let broken_path = "Dokumenty/Zepsuty obraz.docx";
    let broken_bytes = b"docx-with-broken-pictures".to_vec();
    host.register_document(
        broken_bytes.clone(),
        DocumentText {
            status: DocumentStatus::Ok,
            pages: vec!["Notatki z zebrania zarządu".to_owned()],
            truncated: false,
            pictures: vec![
                DocumentPicture {
                    page: 1,
                    entry: "word/media/zly.png".to_owned(),
                },
                DocumentPicture {
                    page: 1,
                    entry: "word/media/brak.png".to_owned(),
                },
            ],
        },
    );
    host.register_document_picture(broken_bytes.clone(), "word/media/zly.png", vec![b'x'; 5000]);
    let c = host.write_vault_file(broken_path, broken_bytes);
    indexer.on_vault_changed(&[c]);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    let p = indexer.page(broken_path, 1).unwrap();
    assert_eq!(p.source, PageSource::OcrFailed);
    assert_eq!(p.text, "Notatki z zebrania zarządu");
}

#[test]
fn ocr_interrupted_and_preempted_by_new_text_file() {
    // tst_attachmentindexer::ocrInterruptedGoesOn.
    let host = setup_standard_vault();
    let cancel_once = Arc::new(AtomicBool::new(true));
    let cancel_flag = Arc::clone(&cancel_once);
    host.set_ocr_responder(Arc::new(move |image, _dpi, _langs, _cancelled| {
        if cancel_flag.swap(false, Ordering::AcqRel) {
            return OcrResult {
                ok: false,
                cancelled: true,
                error: String::new(),
                words: Vec::new(),
            };
        }
        let text = match image.bytes.as_slice() {
            b"board-image" => "powoli",
            b"scan-page-1" => "calka",
            b"lecture-slide-2" => "slajd",
            _ => "tekst",
        };
        OcrResult {
            ok: true,
            cancelled: false,
            error: String::new(),
            words: vec![OcrWord {
                text: text.to_owned(),
                bounds: OcrBox::new(10, 10, 100, 30),
                line: 0,
                block: 0,
                confidence: 95.0,
            }],
        }
    }));

    let mut indexer = open_indexer(&host, true);
    indexer.complete_probe();

    // Step until we enter Recognizing (text extraction finishes first, then OCR starts).
    let mut saw_recognizing = false;
    for _ in 0..20 {
        let outcome = indexer.step_worker();
        if indexer.state() == IndexerState::Recognizing {
            saw_recognizing = true;
            // Enqueue a brand-new PDF while OCR is in progress: text must preempt OCR!
            let copy = "assets/kopia wykładu.pdf";
            host.set_pdf(
                copy,
                FakePdf::Pages(vec![
                    FakePdfPage {
                        text: "Kopia wykładu: gęślą jaźń i tekst".to_owned(),
                        ..FakePdfPage::default()
                    },
                    FakePdfPage {
                        text: "2".to_owned(),
                        rendered: Some(OcrImage {
                            size: PixelSize::new(1000, 1400),
                            bytes: b"lecture-slide-2".to_vec(),
                        }),
                        ..FakePdfPage::default()
                    },
                ]),
            );
            let change = host.write_vault_file(copy, b"pdf-lecture-copy".to_vec());
            indexer.on_vault_changed(&[change]);
            // Next step processes the new text file first!
            assert_eq!(indexer.step_worker(), StepOutcome::Progressed);
            assert!(indexer.index().contains(copy));
            break;
        }
        if outcome == StepOutcome::Idle {
            break;
        }
    }
    assert!(saw_recognizing);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);

    // Every file & OCR page was eventually completed despite both mid-page cancel and preemption.
    assert!(hit_for(&indexer.search_all("tablica", 10), BOARD).is_some());
    assert!(hit_for(&indexer.search_all("powoli", 10), BOARD).is_some());
    assert_eq!(indexer.page(LECTURE, 2).unwrap().source, PageSource::Ocr);
    assert_eq!(
        indexer.page("assets/kopia wykładu.pdf", 2).unwrap().source,
        PageSource::Ocr
    );
}

#[test]
fn clear_cache_and_detach() {
    // tst_attachmentindexer::clearCache.
    let host = setup_standard_vault();
    let mut indexer = open_indexer(&host, false);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    indexer.save_manifest();
    assert!(!host.record_timestamps(CACHE_DIR).is_empty());
    assert!(host.cache_file_exists(MANIFEST_FILE));

    indexer.clear_cache();
    assert_eq!(indexer.cache_bytes(), 0);
    assert!(!host.cache_file_exists(MANIFEST_FILE));
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert!(hit_for(&indexer.search_all("tablica", 10), BOARD).is_some());
    assert!(hit_for(&indexer.search_all("zolw", 10), LECTURE).is_some());
    assert!(indexer.cache_bytes() > 0);

    indexer.detach();
    assert_eq!(indexer.indexed_files(), 0);
    assert!(indexer.search_all("tablica", 10).is_empty());
    assert!(!indexer.attached());
}

#[test]
fn cache_pruning_preserves_other_notebooks_manifests() {
    let host = setup_standard_vault();
    // Another notebook's manifest referencing one record hash.
    let kept_hash = vec![0xAA; 32];
    let kept_name = record_file_name(&kept_hash);
    let mut other_manifest = brulion_attachments::Manifest::new();
    other_manifest.insert(
        "other/doc.pdf".to_owned(),
        brulion_attachments::ManifestEntry {
            size: 50,
            mtime: 10,
            hash: kept_hash,
        },
    );
    host.write_cache_file(
        &format!("{CACHE_DIR}/notebooks/other.manifest"),
        &brulion_attachments::encode_manifest(&other_manifest),
    );
    host.insert_cache_file_with_mtime(&format!("{CACHE_DIR}/{kept_name}"), vec![1u8; 400], 10);
    host.insert_cache_file_with_mtime(&format!("{CACHE_DIR}/dead_oldest.bat"), vec![2u8; 400], 20);
    host.insert_cache_file_with_mtime(&format!("{CACHE_DIR}/dead_newer.bat"), vec![3u8; 400], 30);

    let mut indexer = open_indexer(&host, false);
    indexer.set_cache_cap(900);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);

    // Other notebook's record kept, oldest orphan pruned!
    assert!(host.cache_file_exists(&format!("{CACHE_DIR}/{kept_name}")));
    assert!(!host.cache_file_exists(&format!("{CACHE_DIR}/dead_oldest.bat")));
    assert!(
        indexer.cache_bytes() <= 900
            || !host.cache_file_exists(&format!("{CACHE_DIR}/dead_newer.bat"))
    );
}

#[test]
fn sync_waiting_and_unavailable_states() {
    let host = setup_standard_vault();
    host.set_pdf_idle_suspended(true);
    let mut indexer = open_indexer(&host, false);
    assert_eq!(indexer.step_worker(), StepOutcome::Waiting);
    assert_eq!(indexer.state(), IndexerState::Waiting);
    assert_eq!(
        settings::status_text(&indexer),
        "Waiting for the sync to end."
    );

    host.set_pdf_idle_suspended(false);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert_eq!(indexer.state(), IndexerState::Idle);
    assert!(indexer.indexed_files() > 0);

    // Unavailable when PDF, document text, and OCR are all absent.
    let bare = Arc::new(FakeAttachmentHost::new("/Wasm"));
    bare.set_pdf_text_available(false);
    bare.set_document_text_available(false);
    bare.set_ocr_backend("none", "unsupported");
    let bare_indexer = AttachmentIndexer::new(bare);
    assert_eq!(bare_indexer.state(), IndexerState::Unavailable);
    assert_eq!(bare_indexer.state_str(), "unavailable");
    assert_eq!(
        settings::status_text(&bare_indexer),
        "This version of Brulion reads no PDFs and recognizes no text."
    );
}

#[test]
fn chunked_posting_leases_periodic_ocr_saves_and_guards() {
    let host = Arc::new(FakeAttachmentHost::new("/Big"));
    // 30-page text PDF -> exceeds PAGES_PER_LEASE (16) and PAGES_PER_POST (24).
    let long_pdf = "assets/Skrypt.pdf";
    let mut pages = Vec::new();
    for i in 1..=30 {
        pages.push(FakePdfPage {
            text: format!("Strona {i}: całka oznaczona i pochodna funkcji ciągłej"),
            ..FakePdfPage::default()
        });
    }
    host.set_pdf(long_pdf, FakePdf::Pages(pages));
    host.write_vault_file(long_pdf, b"long-pdf-bytes".to_vec());

    // Symlink skipped, non-decodable picture format name-only.
    host.write_vault_file("assets/link.pdf", b"symlink".to_vec());
    host.mark_symlink("assets/link.pdf", true);
    host.set_decodable_formats(&["png", "jpg"]);
    host.write_vault_file("assets/obraz.webp", b"webp-bytes".to_vec());

    let mut indexer = open_indexer(&host, false);
    // Step raw on the long PDF (first in sorted order: link.pdf is skipped, then obraz.webp, then Skrypt.pdf).
    let mut apply_file_pages = 0usize;
    let mut apply_pages_chunks = 0usize;
    loop {
        let (outcome, msgs) = indexer.step_worker_raw();
        for msg in msgs {
            match &msg {
                WorkerMessage::ApplyFile { path, prepared, .. } if path == long_pdf => {
                    apply_file_pages = prepared.pages.len();
                }
                WorkerMessage::ApplyPages { path, pages, .. } if path == long_pdf => {
                    apply_pages_chunks += 1;
                    assert!(pages.len() <= PAGES_PER_POST);
                }
                _ => {}
            }
            indexer.apply_worker_message(msg);
        }
        if outcome != StepOutcome::Progressed {
            break;
        }
    }
    assert_eq!(apply_file_pages, PAGES_PER_POST);
    assert_eq!(apply_pages_chunks, 1); // remaining 6 pages
    assert_eq!(indexer.index().indexed_pages(long_pdf), 30);
    assert!(!indexer.index().contains("assets/link.pdf"));
    assert!(
        hit_for(&indexer.search_all("obraz", 10), "assets/obraz.webp")
            .unwrap()
            .name_only
    );
    // 1 initial open + ceil(30 / 16) = 3 PDF opens, 0 leases left open.
    assert_eq!(host.pdf_open_calls(), 3);
    assert_eq!(host.open_pdf_leases(), 0);

    // 10-page scanned PDF -> OCR_PAGES_PER_SAVE (8) saves at page 8 and again at page 10.
    let scanned = "assets/Skan10.pdf";
    let scan_pages: Vec<FakePdfPage> = (1..=10)
        .map(|i| FakePdfPage {
            text: String::new(),
            rendered: Some(OcrImage {
                size: PixelSize::new(1000, 1400),
                bytes: format!("s{i}").into_bytes(),
            }),
            ..FakePdfPage::default()
        })
        .collect();
    host.set_pdf(scanned, FakePdf::Pages(scan_pages));
    let ocr_count = Arc::new(AtomicUsize::new(0));
    let ocr_count_c = Arc::clone(&ocr_count);
    host.set_ocr_responder(Arc::new(move |_img, _dpi, _langs, _cancelled| {
        let n = ocr_count_c.fetch_add(1, Ordering::AcqRel) + 1;
        OcrResult {
            ok: true,
            cancelled: false,
            error: String::new(),
            words: vec![OcrWord {
                text: format!("Strona{n}"),
                bounds: OcrBox::new(10, 10, 80, 20),
                line: 0,
                block: 0,
                confidence: 95.0,
            }],
        }
    }));
    indexer.complete_probe();
    indexer.set_ocr_enabled(true);
    let change = host.write_vault_file(scanned, b"scan10-bytes".to_vec());
    indexer.on_vault_changed(&[change]);
    let mut record_saves = 0usize;
    loop {
        let (outcome, msgs) = indexer.step_worker_raw();
        for msg in msgs {
            if let WorkerMessage::RecordSaved { ref path, .. } = msg
                && path == scanned
            {
                record_saves += 1;
            }
            indexer.apply_worker_message(msg);
        }
        if outcome != StepOutcome::Progressed {
            break;
        }
    }
    assert_eq!(record_saves, 2); // saved after 8 pages and after final 2 pages
    assert_eq!(indexer.index().indexed_pages(scanned), 10);
    assert!(settings::notebook_text(&indexer).contains("file(s) read"));

    // Stale generation messages are ignored.
    let rev_before = indexer.revision();
    indexer.apply_worker_message(WorkerMessage::ApplyFile {
        generation: 999_999,
        path: "stale.pdf".to_owned(),
        entry: Default::default(),
        prepared: Default::default(),
    });
    assert_eq!(indexer.revision(), rev_before);
    assert!(!indexer.index().contains("stale.pdf"));

    // Non-reaching vault path is ignored on Created.
    host.write_vault_file("outside.pdf", b"x".to_vec());
    host.mark_reaches("outside.pdf", false);
    indexer.on_vault_changed(&[VaultChange::new(
        ChangeType::Created,
        "outside.pdf",
        ChangeSource::External,
    )]);
    assert_eq!(indexer.run_until_idle(), StepOutcome::Idle);
    assert!(!indexer.index().contains("outside.pdf"));
}
