//! Port of `tests/app/pdf/tst_pdfviewmodel.cpp` (all 28 test functions and every data row) plus
//! OCR fallback search, reader pool idle expiry, and PDF text/search/link helper tests.

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_pdf::testing::{FakeClock, FakeDocument, FakePage, FakePdfBackend, FakePdfHost};
use brulion_app_pdf::{
    IntRect, IntSize, MAX_PDF_FULL_SIDE, OcrText, PdfLink, PdfPageLayout, PdfPagePictures,
    PdfPictureRequest, PdfReaderPool, PdfTextRange, PdfViewModel, PdfVisiblePages, ReaderPoolEvent,
    Status, ViewModelEvent, VisiblePageRole, VisiblePagesEvent, find_pdf_text, parse_picture_id,
    pdf_clean_title, pdf_copy_text, pdf_link_url_allowed, pdf_match_spellings, pdf_page_pixels,
    pdf_range_between, pdf_render_dpi, pdf_word_at, picture_pixels,
};
use brulion_attachments::{Page as AttachmentPage, PageSource, Word, ocr_char_boxes};
use brulion_qt::geom::{Point, Rect, Size};
use brulion_qt::simplified;

const A4: Size = Size::new(595.0, 842.0);
const A4_LANDSCAPE: Size = Size::new(842.0, 595.0);

fn fixture_bytes(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/data/pdf")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

struct TestEnv {
    clock: Arc<FakeClock>,
    backend: Arc<FakePdfBackend>,
    pool: PdfReaderPool,
    host: Rc<FakePdfHost>,
}

impl TestEnv {
    fn new() -> Self {
        let clock = Arc::new(FakeClock::new(0, 1_700_000_000));
        let backend = Arc::new(FakePdfBackend::new());
        let host = Rc::new(FakePdfHost::new(Arc::clone(&clock)));

        // wyklad.pdf: 3 pages matching tests/data/pdf/make-fixtures.sh.
        let wyklad = FakeDocument {
            pages: vec![
                FakePage::with_line(A4, "Wykład 3 — Zażółć gęślą jaźń", 60.0, 100.0, 10.0, 20.0),
                FakePage::blank(A4_LANDSCAPE),
                FakePage::with_line(A4, "Strona trzecia: żółw", 60.0, 100.0, 10.0, 20.0),
            ],
            ..FakeDocument::default()
        };
        backend.insert("/fixtures/wyklad.pdf", wyklad.clone());
        host.add_file("/fixtures/wyklad.pdf");

        // zaszyfrowany.pdf: wyklad with user password "tajne".
        let mut locked = wyklad;
        locked.password = Some("tajne".to_owned());
        backend.insert("/fixtures/zaszyfrowany.pdf", locked);
        host.add_file("/fixtures/zaszyfrowany.pdf");

        // spis.pdf: real outline parsed from tests/data/pdf/spis.pdf + links on page 1.
        let mut page1 = FakePage::with_line(
            Size::new(595.0, 842.0),
            "Spis treści",
            55.0,
            80.0,
            10.0,
            18.0,
        );
        page1.links = vec![
            PdfLink {
                rect: Rect::new(55.0, 842.0 - 724.0, 120.0, 18.0),
                page: 2,
                top: 0.5,
                url: String::new(),
            },
            PdfLink {
                rect: Rect::new(55.0, 200.0, 180.0, 18.0),
                page: 0,
                top: -1.0,
                url: "https://example.org/brulion?q=%C5%BC%C3%B3%C5%82w".to_owned(),
            },
            PdfLink {
                rect: Rect::new(55.0, 240.0, 120.0, 18.0),
                page: 3,
                top: -1.0,
                url: String::new(),
            },
            // Hostile javascript: link must be filtered out.
            PdfLink {
                rect: Rect::new(55.0, 280.0, 120.0, 18.0),
                page: 0,
                top: -1.0,
                url: "javascript:alert(1)".to_owned(),
            },
        ];
        let mut spis = FakeDocument {
            pages: vec![
                page1,
                FakePage::blank(Size::new(595.0, 842.0)),
                FakePage::blank(Size::new(595.0, 842.0)),
            ],
            ..FakeDocument::default()
        };
        spis.set_outline_from_pdf_bytes(&fixture_bytes("spis.pdf"));
        backend.insert("/fixtures/spis.pdf", spis);
        host.add_file("/fixtures/spis.pdf");

        // skan.pdf: 1 page with no text.
        backend.insert(
            "/fixtures/skan.pdf",
            FakeDocument {
                pages: vec![FakePage::blank(Size::new(595.0, 842.0))],
                ..FakeDocument::default()
            },
        );
        host.add_file("/fixtures/skan.pdf");

        let pool = PdfReaderPool::new(
            Arc::clone(&backend) as Arc<dyn brulion_app_pdf::PdfBackend>,
            Arc::clone(&clock) as Arc<dyn brulion_app_pdf::MonotonicClock>,
        );
        Self {
            clock,
            backend,
            pool,
            host,
        }
    }

    fn opened(&self, file: &str, w: f64, h: f64, max_fit: f64) -> PdfViewModel {
        let mut model = PdfViewModel::new(
            self.pool.clone(),
            Rc::clone(&self.host) as Rc<dyn brulion_app_pdf::PdfHost>,
        );
        model.set_viewport_width(w);
        model.set_viewport_height(h);
        model.set_margin(24.0);
        model.set_gap(12.0);
        model.set_max_fit_width(max_fit);
        model.set_file(file);
        model.set_version("1");
        model
    }
}

/// Checks that every incremental `VisiblePagesEvent` mirrors `PdfViewModel::visible_pages()`.
struct VisibleMirror {
    pages: Vec<i32>,
}

impl VisibleMirror {
    fn new() -> Self {
        Self { pages: Vec::new() }
    }

    fn apply(&mut self, model: &mut PdfViewModel) {
        let events = model.take_visible_page_events();
        for ev in events {
            match ev {
                VisiblePagesEvent::RowsInserted { first, last } => {
                    assert!(first <= self.pages.len());
                    for row in first..=last {
                        let page = model.visible_page_row(row).map_or(0, |r| r.page);
                        self.pages.insert(row, page);
                    }
                }
                VisiblePagesEvent::RowsRemoved { first, last } => {
                    assert!(last < self.pages.len());
                    self.pages.drain(first..=last);
                }
                VisiblePagesEvent::DataChanged { first, last, .. } => {
                    assert!(last < self.pages.len());
                    for (row, slot) in self.pages.iter_mut().enumerate().take(last + 1).skip(first)
                    {
                        *slot = model.visible_page_row(row).map_or(0, |r| r.page);
                    }
                }
            }
        }
        assert_eq!(self.pages.len(), model.visible_pages().row_count());
        for (row, &p) in self.pages.iter().enumerate() {
            assert_eq!(p, model.visible_page_row(row).unwrap().page);
        }
    }
}

#[test]
fn opens() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 800.0, 600.0, 1e6);
    assert_eq!(model.status(), Status::Loading);
    assert!(model.reload_queued());
    model.drain_jobs();

    assert_eq!(model.status(), Status::Ready);
    assert_eq!(model.page_count(), 3);
    assert_eq!(model.total_pages(), 3);
    assert!(model.fit_width());
    assert_eq!(model.current_page(), 1);
    assert!((model.page_rect(2).width() - (800.0 - 48.0)).abs() < 0.5);
    assert!(model.page_rect(1).width() < model.page_rect(2).width());
    assert!(model.content_height() > model.page_rect(3).bottom());
    assert!(model.page_url(1).starts_with("image://pdfview/"));
    assert!(model.page_url(1).contains("page=1"));
    assert!(model.page_url(4).is_empty());
}

#[test]
fn locked() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/zaszyfrowany.pdf", 800.0, 600.0, 1e6);
    model.drain_jobs();
    assert_eq!(model.status(), Status::Failed);
    assert!(model.locked());
    assert!(model.error().contains("password"), "{}", model.error());
    assert_eq!(model.page_count(), 0);
}

#[test]
fn missing() {
    let env = TestEnv::new();
    let mut model = env.opened("/tmp/nie ma – żółw.pdf", 800.0, 600.0, 1e6);
    model.drain_jobs();
    assert_eq!(model.status(), Status::Failed);
    assert!(!model.locked());
    assert!(model.error().contains("no longer"), "{}", model.error());

    // File exists on disk, but is not a valid PDF.
    let html = "/tmp/strona.pdf";
    env.host.add_file(html);
    env.backend.insert(
        html,
        FakeDocument {
            unreadable: true,
            ..FakeDocument::default()
        },
    );
    model.set_file(html);
    model.drain_jobs();
    assert_eq!(model.status(), Status::Failed);
    assert!(
        model.error().contains("cannot be read"),
        "{}",
        model.error()
    );
}

#[test]
fn visible_pages() {
    let env = TestEnv::new();
    let mut mirror = VisibleMirror::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 800.0, 800.0, 1e6);
    model.drain_jobs();
    mirror.apply(&mut model);
    assert_eq!(model.status(), Status::Ready);
    assert!(model.visible_pages().row_count() >= 1);
    assert_eq!(model.visible_page_row(0).unwrap().page, 1);
    assert!(
        PdfVisiblePages::role_names()
            .iter()
            .any(|&(r, name)| r == VisiblePageRole::BaseWidth && name == "baseWidth")
    );

    let end_y = model.content_height() - 800.0;
    model.set_viewport(0.0, end_y);
    mirror.apply(&mut model);
    let rows = model.visible_pages().row_count();
    assert_eq!(model.visible_page_row(rows - 1).unwrap().page, 3);
    assert!(model.visible_page_row(0).unwrap().page > 1);
    assert_eq!(model.current_page(), 3);

    for row in 0..rows {
        let r = model.visible_page_row(row).unwrap();
        assert!(
            r.base_width * r.base_height
                <= 800.0 * 800.0 * 1.01 + 2.0 * (r.base_width + r.base_height)
        );
    }
}

#[test]
fn zoom_keeps_anchor() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 800.0, 600.0, 1e6);
    model.drain_jobs();
    model.set_viewport(0.0, 100.0);
    let centre = Point::new(400.0, 300.0);
    let before = model.page_rect(1);
    let content = Point::new(centre.x, 100.0 + centre.y);
    let fx = (content.x - before.x) / before.width();
    let fy = (content.y - before.y) / before.height();
    let percent = model.zoom_percent();

    let at = model.zoom_around(2.0, centre);
    assert!(!model.fit_width());
    assert!(f64::from(model.zoom_percent()) > f64::from(percent) * 1.9);
    assert!(model.content_width() > 800.0);
    let after = model.page_rect(1);
    assert!((at.x + centre.x - (after.x + fx * after.width())).abs() < 0.5);
    assert!((at.y + centre.y - (after.y + fy * after.height())).abs() < 0.5);

    model.set_viewport(at.x, at.y);
    model.fit_to_width(centre);
    assert!(model.fit_width());
    assert_eq!(model.zoom_percent(), percent);

    model.set_scale_around(1.0 * 96.0 / 72.0, centre);
    assert_eq!(model.zoom_percent(), 100);
    model.zoom_around(1000.0, centre);
    assert_eq!(model.zoom_percent(), 800);
}

#[test]
fn detail_only_zoomed_in() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 800.0, 1200.0, 500.0);
    model.drain_jobs();
    model.settle();
    assert!(model.detail(1).is_none());

    model.set_scale_around(4.0 * 96.0 / 72.0, Point::new(400.0, 600.0));
    assert!(model.detail(1).is_none());
    assert!(model.settle_timer_active());
    let _ = model.take_events();
    let _ = model.take_visible_page_events();

    model.fire_settle_timer();
    assert!(!model.settle_timer_active());
    assert!(model.take_events().contains(&ViewModelEvent::DetailChanged));

    let mut with_detail = 0;
    for page in 1..=3 {
        let Some(d) = model.detail(page) else {
            continue;
        };
        with_detail += 1;
        assert!(d.url.contains("clip="));
        assert!(d.width <= 800.0 + 256.0);
        assert!(d.height <= 1200.0 + 256.0);
        assert_eq!(d.rect, Rect::new(d.x, d.y, d.width, d.height));
    }
    assert!(with_detail >= 1);

    let mut rows_with_detail = 0;
    for row in 0..model.visible_pages().row_count() {
        let r = model.visible_page_row(row).unwrap();
        let d = model.detail(r.page);
        match d {
            Some(tile) => {
                assert_eq!(r.detail_url, tile.url);
                assert_eq!(r.detail_box, tile.rect);
                rows_with_detail += 1;
            }
            None => {
                assert!(r.detail_url.is_empty());
                assert!(r.detail_box.is_null());
            }
        }
    }
    assert_eq!(rows_with_detail, with_detail);

    let _ = model.take_visible_page_events();
    model.settle();
    let page_events = model.take_visible_page_events();
    assert!(page_events.iter().any(|e| matches!(
        e,
        VisiblePagesEvent::DataChanged { roles, .. } if roles.contains(&VisiblePageRole::DetailUrl)
    )));
}

#[test]
fn search() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 800.0, 600.0, 1e6);
    model.drain_jobs();
    assert!(model.search_available());
    let _ = model.take_events();

    model.set_search_text("ŻÓŁW");
    assert!(model.searching());
    assert!(model.search_timer_active());
    model.fire_search_timer();
    model.drain_jobs();

    assert!(!model.searching());
    assert_eq!(model.searched_pages(), 3);
    assert_eq!(model.hit_count(), 1);
    assert_eq!(model.current_hit(), Some(0));
    let hits3 = model.hit_rects(3);
    assert!(!hits3.is_empty());
    assert!(model.hit_rects(1).is_empty());
    assert!(hits3[0].current);
    assert_eq!(
        hits3[0].rect,
        Rect::new(hits3[0].x, hits3[0].y, hits3[0].width, hits3[0].height)
    );
    assert!(
        model
            .take_events()
            .iter()
            .any(|e| matches!(e, ViewModelEvent::MoveViewport { .. }))
    );
    assert_eq!(model.current_page(), 3);

    let next = model.next_hit().expect("next hit");
    assert!(next.y.is_finite());
    assert!(next.y + 600.0 > model.page_rect(3).top());

    model.set_search_text("gesla");
    model.fire_search_timer();
    model.drain_jobs();
    assert!(!model.searching());
    assert_eq!(model.searched_pages(), 3);
    assert_eq!(model.hit_count(), 1);
    assert!(!model.hit_rects(1).is_empty());
    assert!(!model.textless());

    model.set_search_text("nie ma takiego słowa");
    model.fire_search_timer();
    model.drain_jobs();
    assert!(!model.searching());
    assert_eq!(model.searched_pages(), 3);
    assert_eq!(model.hit_count(), 0);
    assert!(model.next_hit().is_none());

    model.clear_search();
    assert!(model.search_text().is_empty());
    assert_eq!(model.hit_count(), 0);
}

#[test]
fn new_text_cancels() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 800.0, 600.0, 1e6);
    model.drain_jobs();

    model.set_search_text("gesla");
    model.fire_search_timer();
    let stale_jobs = model.take_jobs();
    assert_eq!(stale_jobs.len(), 1);

    model.set_search_text("zolw");
    assert!(stale_jobs[0].is_cancelled());
    // Even if stale results were somehow delivered, they are ignored by job id.
    for job in stale_jobs {
        for res in job.run(&env.pool) {
            model.apply_job_result(res);
        }
    }
    model.fire_search_timer();
    model.drain_jobs();
    assert!(!model.searching());
    assert_eq!(model.searched_pages(), 3);
    assert_eq!(model.search_text(), "zolw");
    assert_eq!(model.hit_count(), 1);
    assert!(model.hit_rects(1).is_empty());
}

#[test]
fn textless_and_ocr_fallback() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/skan.pdf", 800.0, 600.0, 1e6);
    model.drain_jobs();
    model.set_search_text("żółw");
    model.fire_search_timer();
    model.drain_jobs();
    assert!(!model.searching());
    assert_eq!(model.searched_pages(), 1);
    assert!(model.textless());
    assert_eq!(model.hit_count(), 0);

    // Now wire OCR text via brulion-attachments' ocr_char_boxes (UTF-16 unit boxes).
    let ocr_page = AttachmentPage {
        source: PageSource::Ocr,
        text: "Zażółć gęślą żółw".to_owned(),
        ocr_languages: "pol".to_owned(),
        words: vec![
            Word {
                start: 0,
                length: 6,
                bounds: Rect::new(0.1, 0.2, 0.2, 0.04),
            },
            Word {
                start: 7,
                length: 5,
                bounds: Rect::new(0.32, 0.2, 0.18, 0.04),
            },
            Word {
                start: 13,
                length: 4,
                bounds: Rect::new(0.52, 0.2, 0.16, 0.04),
            },
        ],
    };
    let ocr_boxes = ocr_char_boxes(&ocr_page);
    let ocr_text = ocr_page.text.clone();
    model.set_ocr_lookup(Some(Arc::new(move |file, _ver, page| {
        if file == "/fixtures/skan.pdf" && page == 1 {
            Some(OcrText {
                text: ocr_text.clone(),
                boxes: ocr_boxes.clone(),
            })
        } else {
            None
        }
    })));
    model.clear_search();
    model.set_search_text("ZOLW");
    model.fire_search_timer();
    model.drain_jobs();
    assert!(!model.textless());
    assert_eq!(model.hit_count(), 1);
    let rects = model.hit_rects(1);
    assert_eq!(rects.len(), 1);
    assert!((rects[0].x - 0.52).abs() < 0.01);
    assert!((rects[0].y - 0.2).abs() < 0.01);
}

#[test]
fn search_turned_off() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 800.0, 600.0, 1e6);
    model.drain_jobs();
    model.set_search_available(false);
    model.set_search_text("zolw");
    assert!(!model.search_timer_active());
    assert!(!model.searching());
    assert_eq!(model.hit_count(), 0);
}

#[test]
fn current_page_at_the_end() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 400.0, 900.0, 1e6);
    model.drain_jobs();
    assert!((model.page_rect(2).width() - (400.0 - 48.0)).abs() < 0.5);
    let end = model.content_height() - 900.0;
    assert!(end > 0.0);
    model.set_viewport(0.0, end);
    assert_eq!(model.current_page(), 3);
    let two = model.position_for_page(2, 0.0);
    model.set_viewport(two.x, two.y);
    model.pin_page(2);
    assert_eq!(model.current_page(), 2);
    model.set_viewport(0.0, two.y - 40.0);
    assert!(model.current_page() != 2 || model.page_rect(2).top() <= two.y - 40.0 + 0.4 * 900.0);
    model.pin_page(99);
    assert_eq!(model.current_page(), 3);
}

#[test]
fn jump_before_the_sizes_keeps_page() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 400.0, 900.0, 1e6);
    model.drain_jobs();
    let _ = model.take_events();
    assert!(model.page_rect(2).width() > model.page_rect(2).height());
    let two = model.position_for_page(2, 0.0);
    assert!(model.content_height() - 900.0 < model.page_rect(2).top());
    model.set_viewport(two.x, two.y);
    model.pin_page(2);
    assert_eq!(model.current_page(), 2);

    model.set_version("2");
    // Step ONLY the Open job (before ReadSizes runs): page 2 is still guessed as portrait.
    assert!(model.step_next_job());
    assert_eq!(model.status(), Status::Ready);
    assert!(model.page_rect(2).height() > model.page_rect(2).width());

    // Now drain ReadSizes + outline + links and follow MoveViewport events like the Flickable.
    let mut view_y = two.y;
    let mut sync_view = |m: &mut PdfViewModel| {
        for ev in m.take_events() {
            if let ViewModelEvent::MoveViewport { x, y } = ev {
                view_y = y;
                m.set_viewport(x, y);
            }
        }
    };
    sync_view(&mut model);
    while model.step_next_job() {
        sync_view(&mut model);
    }

    assert!(model.page_rect(2).width() > model.page_rect(2).height());
    assert_eq!(model.current_page(), 2);
    assert!((view_y - model.position_for_page(2, 0.0).y).abs() < 0.5);

    // Manual scroll clears the pin.
    model.set_viewport(0.0, 0.0);
    assert_eq!(model.current_page(), 1);
    let end = model.content_height() - 900.0;
    model.set_viewport(0.0, end);
    assert_eq!(model.current_page(), 3);
}

#[test]
fn new_version_keeps_page() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 800.0, 600.0, 1e6);
    model.drain_jobs();
    let third = model.position_for_page(3, 0.0);
    model.set_viewport(third.x, third.y);
    assert_eq!(model.current_page(), 3);
    let _ = model.take_events();

    model.set_version("2");
    model.drain_jobs();
    let moved_y = model
        .take_events()
        .into_iter()
        .rev()
        .find_map(|e| match e {
            ViewModelEvent::MoveViewport { y, .. } => Some(y),
            _ => None,
        })
        .expect("MoveViewport emitted");
    assert_eq!(model.status(), Status::Ready);
    assert_eq!(model.current_page(), 3);
    assert!(moved_y > model.page_rect(2).top());
}

#[test]
fn failed_page() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 800.0, 800.0, 1e6);
    model.drain_jobs();
    let _ = model.take_visible_page_events();

    env.pool.report_failure("/fixtures/wyklad.pdf", "1", 1);
    for ev in env.pool.take_events() {
        let ReaderPoolEvent::PageFailed {
            file,
            version,
            page,
        } = ev;
        model.on_page_failed(&file, &version, page);
    }
    assert!(model.visible_page_row(0).unwrap().failed);

    // Another version's failure is ignored.
    model.on_page_failed("/fixtures/wyklad.pdf", "stara", 2);
    assert!(!model.visible_page_row(1).unwrap().failed);
}

#[test]
fn long_pdf_300_pages() {
    let env = TestEnv::new();
    let path = "/fixtures/dlugi-wyklad.pdf";
    let mut pages = Vec::with_capacity(300);
    for p in 1..=300 {
        pages.push(FakePage::with_line(
            A4,
            format!("Strona {p}, wiersz 29: zażółć gęślą jaźń"),
            50.0,
            60.0,
            8.0,
            16.0,
        ));
    }
    env.backend.insert(
        path,
        FakeDocument {
            pages,
            ..FakeDocument::default()
        },
    );
    env.host.add_file(path);

    let mut model = env.opened(path, 360.0, 740.0, 1e6);
    model.drain_jobs();
    assert_eq!(model.status(), Status::Ready);
    assert_eq!(model.page_count(), 300);

    model.set_search_text("wiersz 29:");
    model.fire_search_timer();
    model.drain_jobs();
    assert!(!model.searching());
    assert_eq!(model.searched_pages(), 300);
    assert_eq!(model.hit_count(), 300);
}

#[test]
fn selection() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 800.0, 600.0, 1e6);
    model.drain_jobs();
    assert!(model.selection_available());
    let _ = model.take_events();

    model.select_text(
        1,
        Point::new(0.01, 110.0 / 842.0),
        Point::new(0.99, 110.0 / 842.0),
    );
    model.drain_jobs();
    assert_eq!(
        simplified(model.selected_text()),
        "Wykład 3 — Zażółć gęślą jaźń"
    );
    assert_eq!(model.selection_page(), 1);
    let rects = model.selection_rects(1);
    assert_eq!(rects.len(), 1);
    assert!(rects[0].x > 0.05 && rects[0].x < 0.15);
    assert!(rects[0].y > 0.05 && rects[0].y < 0.16);
    assert_eq!(
        rects[0].rect,
        Rect::new(rects[0].x, rects[0].y, rects[0].width, rects[0].height)
    );
    assert_eq!(model.selection_anchor(), rects[0].rect);
    assert_eq!(model.selection_page_rect(), model.page_rect(1));
    assert!(model.selection_rects(2).is_empty());

    assert!(model.copy_selection());
    assert_eq!(
        simplified(&env.host.clipboard_text()),
        "Wykład 3 — Zażółć gęślą jaźń"
    );

    // Drag supersedes earlier requests: only the newest runs.
    for i in 0..20 {
        model.select_text(
            3,
            Point::new(0.01, 110.0 / 842.0),
            Point::new(0.02 + f64::from(i) * 0.001, 110.0 / 842.0),
        );
    }
    model.select_text(
        3,
        Point::new(0.01, 110.0 / 842.0),
        Point::new(0.99, 110.0 / 842.0),
    );
    model.drain_jobs();
    assert_eq!(simplified(model.selected_text()), "Strona trzecia: żółw");
    assert_eq!(model.selection_page(), 3);

    model.clear_selection();
    model.select_all(3);
    model.drain_jobs();
    assert_eq!(simplified(model.selected_text()), "Strona trzecia: żółw");

    let _ = model.take_events();
    model.clear_selection();
    assert!(model.selected_text().is_empty());
    assert_eq!(model.selection_page(), 0);
    assert!(model.selection_anchor().is_empty());
    assert!(model.selection_page_rect().is_empty());
    assert!(
        model
            .take_events()
            .contains(&ViewModelEvent::SelectionPageRectChanged)
    );
    assert!(!model.copy_selection());

    // Blank slide, out-of-range page, NaN -> no selection.
    model.select_text(2, Point::new(0.0, 0.0), Point::new(1.0, 1.0));
    model.select_text(9, Point::new(0.0, 0.0), Point::new(1.0, 1.0));
    model.select_text(1, Point::new(f64::NAN, 0.0), Point::new(1.0, 1.0));
    model.drain_jobs();
    assert!(model.selected_text().is_empty());

    model.set_selection_available(false);
    model.select_all(1);
    model.drain_jobs();
    assert!(model.selected_text().is_empty());
}

#[test]
fn select_word() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 800.0, 600.0, 1e6);
    model.drain_jobs();

    model.set_search_text("gesla");
    model.fire_search_timer();
    model.drain_jobs();
    assert_eq!(model.hit_count(), 1);
    let hit = &model.hit_rects(1)[0];
    let middle = Point::new(hit.x + hit.width / 2.0, hit.y + hit.height / 2.0);
    model.select_word(1, middle);
    model.drain_jobs();
    assert_eq!(model.selected_text(), "gęślą");

    // Clicking far in the margin (y = 0.9) picks below all text -> empty selection.
    model.select_word(1, Point::new(0.5, 0.9));
    model.drain_jobs();
    assert!(model.selected_text().is_empty());
}

#[test]
fn outline_and_links() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/spis.pdf", 800.0, 600.0, 1e6);
    model.drain_jobs();

    assert_eq!(model.link_rects(1).len(), 3);
    assert_eq!(model.outline().len(), 5);
    let chapter = &model.outline()[1];
    assert_eq!(chapter.title, "Rozdział 2 — żółw");
    assert_eq!(chapter.page, 2);
    assert!((chapter.top - 0.5).abs() < 0.02);
    assert_eq!(model.outline()[2].level, 1);
    assert_eq!(model.outline()[4].page, 0);

    assert_eq!(model.outline_index_for_page(0), None);
    for page in 1..=4 {
        let mut best = None;
        for (i, entry) in model.outline().iter().enumerate() {
            if (1..=page).contains(&entry.page) {
                best = Some(i);
            }
        }
        assert_eq!(model.outline_index_for_page(page), best);
    }
    assert!(model.outline_index_for_page(2).unwrap() >= 1);

    let empty = PdfViewModel::new(
        env.pool.clone(),
        Rc::clone(&env.host) as Rc<dyn brulion_app_pdf::PdfHost>,
    );
    assert_eq!(empty.outline_index_for_page(1), None);

    let at = model.position_for_target(2, 0.5);
    let page2 = model.page_rect(2);
    assert!((at.y - (page2.y + page2.height() / 2.0 - 12.0)).abs() < 0.5);
    assert_eq!(
        model.position_for_target(3, -1.0),
        model.position_for_page(3, 0.0)
    );
    assert_eq!(
        model.position_for_target(9, -1.0),
        model.position_for_page(3, 0.0)
    );

    let links = model.link_rects(1);
    assert_eq!(links[0].page, 2);
    assert!(links[0].url.is_empty());
    assert_eq!(
        links[1].url,
        "https://example.org/brulion?q=%C5%BC%C3%B3%C5%82w"
    );
    assert_eq!(links[2].page, 3);
    assert!((links[0].x - 55.0 / 595.0).abs() < 0.01);
    assert!((links[0].y - (842.0 - 724.0) / 842.0).abs() < 0.01);
    assert_eq!(
        links[0].rect,
        Rect::new(links[0].x, links[0].y, links[0].width, links[0].height)
    );
    assert!(model.link_rects(2).is_empty());

    // Switching files clears outline and links.
    model.set_file("/fixtures/wyklad.pdf");
    model.drain_jobs();
    assert_eq!(model.status(), Status::Ready);
    assert!(model.outline().is_empty());
    assert!(model.link_rects(1).is_empty());
    assert_eq!(model.page_count(), 3);
}

#[test]
fn password() {
    let env = TestEnv::new();
    let file = "/fixtures/zaszyfrowany.pdf";
    let mut model = env.opened(file, 800.0, 600.0, 1e6);
    model.drain_jobs();
    assert_eq!(model.status(), Status::Failed);
    assert!(model.locked());
    assert!(model.password_available());
    assert!(!model.password_rejected());
    assert!(!model.unlocked());

    // Wrong password rejected and never kept.
    model.unlock("jawne");
    model.drain_jobs();
    assert!(model.password_rejected());
    assert_eq!(model.status(), Status::Failed);
    assert!(model.locked());
    assert!(env.pool.password(file).is_empty());

    // Right password unlocks and holds password in memory.
    model.unlock("tajne");
    model.drain_jobs();
    assert_eq!(model.status(), Status::Ready);
    assert!(!model.password_rejected());
    assert!(!model.locked());
    assert!(model.unlocked());
    assert_eq!(model.page_count(), 3);
    assert_eq!(env.pool.password(file), "tajne");
    {
        let lease = env.pool.acquire(file, "1", &env.pool.password(file));
        assert!(lease.is_ok());
    }
    // Without password (thumbnails): still locked.
    assert!(env.pool.acquire(file, "1", "").is_err());

    // Search works on the unlocked PDF.
    model.set_search_text("zolw");
    model.fire_search_timer();
    model.drain_jobs();
    assert!(!model.searching());
    assert_eq!(model.hit_count(), 1);

    // New version stays unlocked.
    model.set_version("2");
    model.drain_jobs();
    assert_eq!(model.status(), Status::Ready);
    assert!(model.unlocked());

    // Switching file forgets the held password.
    model.set_file("/fixtures/wyklad.pdf");
    assert!(env.pool.password(file).is_empty());
    model.drain_jobs();
    assert_eq!(model.status(), Status::Ready);
    assert!(!model.unlocked());

    model.set_file(file);
    model.drain_jobs();
    assert_eq!(model.status(), Status::Failed);
    assert!(model.locked());
    assert!(!model.password_rejected());

    // Dropping the model forgets the held password too.
    model.unlock("tajne");
    model.drain_jobs();
    assert_eq!(model.status(), Status::Ready);
    assert_eq!(env.pool.password(file), "tajne");
    drop(model);
    assert!(env.pool.password(file).is_empty());

    // Renderer without password support reports "cannot open".
    let mut other = env.opened(file, 800.0, 600.0, 1e6);
    other.set_password_available(false);
    other.drain_jobs();
    assert_eq!(other.status(), Status::Failed);
    assert!(other.error().contains("cannot open"), "{}", other.error());
}

#[test]
fn two_pages() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 1000.0, 700.0, 1e6);
    model.drain_jobs();
    assert!((model.page_rect(2).width() - (1000.0 - 48.0)).abs() < 0.5);
    assert!(!model.two_pages());

    let p3_y = model.position_for_page(3, 0.0).y;
    model.set_viewport(0.0, p3_y);
    assert_eq!(model.current_page(), 3);
    let _ = model.take_events();

    model.set_two_pages(true);
    assert!(model.two_pages());
    let events = model.take_events();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, ViewModelEvent::SpreadChanged))
            .count(),
        1
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ViewModelEvent::MoveViewport { .. }))
    );
    assert_eq!(model.current_page(), 3);
    assert!((model.page_rect(1).y - model.page_rect(2).y).abs() < 0.5);
    assert!(model.page_rect(2).left() > model.page_rect(1).right());
    assert!(model.page_rect(3).top() > model.page_rect(1).bottom());
    assert!(model.page_rect(2).right() <= 1000.0 - 24.0 + 0.5);
    assert_eq!(
        model.page_at(model.page_rect(2).center().x, model.page_rect(2).center().y),
        2
    );
    assert_eq!(
        model.page_at(model.page_rect(1).center().x, model.page_rect(1).center().y),
        1
    );

    model.set_cover_alone(true);
    assert!((model.page_rect(2).y - model.page_rect(3).y).abs() < 0.5);
    assert!(model.page_rect(2).top() > model.page_rect(1).bottom());
    assert_eq!(model.current_page(), 3);

    model.set_two_pages(false);
    assert!(model.page_rect(2).top() > model.page_rect(1).bottom());
    assert!(model.page_rect(3).top() > model.page_rect(2).bottom());
    assert_eq!(model.current_page(), 3);
    assert_eq!(model.page_at(10.0, 10.0), 1);
}

#[test]
fn reader_pool_passwords() {
    let env = TestEnv::new();
    let pool = &env.pool;
    let file = "/fixtures/zaszyfrowany.pdf";

    pool.hold_password(file, "tajne");
    pool.hold_password(file, "tajne");
    {
        assert!(pool.acquire(file, "v", "tajne").is_ok());
    }
    assert_eq!(pool.idle_count(), 1);
    assert!(pool.acquire(file, "v", "").is_err());
    assert_eq!(pool.idle_count(), 1);

    pool.release_password(file);
    assert_eq!(pool.password(file), "tajne");
    assert_eq!(pool.idle_count(), 1);

    pool.release_password(file);
    assert!(pool.password(file).is_empty());
    assert_eq!(pool.idle_count(), 0);

    // Returned after the last hold -> not kept open.
    {
        assert!(pool.acquire(file, "v", "tajne").is_ok());
    }
    assert_eq!(pool.idle_count(), 0);
    pool.release_password(file);
    pool.hold_password(file, "");
    assert!(pool.password(file).is_empty());
}

#[test]
fn reader_pool_reuses_and_expires() {
    let env = TestEnv::new();
    let pool = &env.pool;
    let file = "/fixtures/wyklad.pdf";
    let opened = pool.opened_count();
    {
        let (_, info) = pool.acquire(file, "v", "").expect("open");
        assert_eq!(info.pages, 3);
    }
    assert_eq!(pool.idle_count(), 1);
    assert!(pool.closer_timer_active());
    {
        let _lease = pool.acquire(file, "v", "").expect("reuse");
        assert_eq!(pool.idle_count(), 0);
    }
    assert_eq!(pool.opened_count(), opened + 1);

    // New version does not reuse or keep the older version.
    {
        let _lease = pool.acquire(file, "w", "").expect("new version");
    }
    assert_eq!(pool.opened_count(), opened + 2);
    assert_eq!(pool.idle_count(), 1);

    // Expiry via monotonic clock.
    env.clock.advance_ms(PdfReaderPool::IDLE_CLOSE_MS - 1);
    pool.close_expired();
    assert_eq!(pool.idle_count(), 1);
    env.clock.advance_ms(1);
    pool.close_expired();
    assert_eq!(pool.idle_count(), 0);
    assert!(!pool.closer_timer_active());

    {
        let _lease = pool.acquire(file, "v", "").expect("reopen");
    }
    pool.forget(file);
    assert_eq!(pool.idle_count(), 0);

    // Capped at MAX_IDLE_PER_FILE per file.
    {
        let mut leases = Vec::new();
        for _ in 0..6 {
            leases.push(pool.acquire(file, "v", "").expect("open").0);
        }
    }
    assert_eq!(pool.idle_count(), PdfReaderPool::MAX_IDLE_PER_FILE);
    assert!(pool.acquire("/fixtures/zaszyfrowany.pdf", "v", "").is_err());
    pool.close_idle();
    assert_eq!(pool.idle_count(), 0);
}

#[test]
fn reader_pool_suspended() {
    let env = TestEnv::new();
    let pool = &env.pool;
    let file = "/fixtures/wyklad.pdf";
    {
        let _lease = pool.acquire(file, "v", "").expect("open");
    }
    assert_eq!(pool.idle_count(), 1);

    pool.suspend_idle();
    assert!(pool.idle_suspended());
    assert_eq!(pool.idle_count(), 0);
    pool.suspend_idle();
    {
        let (lease, _) = pool.acquire(file, "v", "").expect("open while suspended");
        assert_eq!(lease.page_count(), 3);
    }
    assert_eq!(pool.idle_count(), 0);

    pool.resume_idle();
    {
        let _lease = pool.acquire(file, "v", "").expect("still suspended");
    }
    assert_eq!(pool.idle_count(), 0);

    pool.resume_idle();
    pool.resume_idle(); // unpaired resume does nothing
    assert!(!pool.idle_suspended());
    {
        let _lease = pool.acquire(file, "v", "").expect("idle again");
    }
    assert_eq!(pool.idle_count(), 1);
    pool.close_idle();
}

#[test]
fn page_pictures() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 800.0, 600.0, 1e6);
    model.drain_jobs();

    let mut pictures = PdfPagePictures::new(true);
    let url = model.page_url(1);
    let logical = model.page_rect(1).size();
    let pixels = IntSize::new(
        (logical.width * 2.0).round() as i32,
        (logical.height * 2.0).round() as i32,
    );

    assert!(pictures.picture("1/base", &url, pixels).is_null());
    assert_eq!(pictures.pending(), 1);
    pictures.drain_jobs(&env.pool);
    assert_eq!(pictures.take_events().len(), 1);
    assert!(pictures.current("1/base", &url, pixels));

    let page = pictures.picture("1/base", &url, pixels);
    assert_eq!(IntSize::from_pixels(&page), pixels);
    assert_eq!(page.at(2, 2), &[255, 255, 255, 255]);
    assert_eq!(pictures.pending(), 0);

    // Smaller size keeps the previous picture until rendered.
    let half = IntSize::new(logical.width.round() as i32, logical.height.round() as i32);
    assert_eq!(
        IntSize::from_pixels(&pictures.picture("1/base", &url, half)),
        pixels
    );
    assert!(!pictures.current("1/base", &url, half));
    pictures.drain_jobs(&env.pool);
    let resized = pictures.picture("1/base", &url, half);
    assert_eq!(resized.width as i32, half.width);
    assert!((resized.height as i32 - half.height).abs() <= 1);

    // Second page, then keep only it.
    let url2 = model.page_url(2);
    assert!(pictures.picture("2/base", &url2, half).is_null());
    assert_eq!(pictures.count(), 2);
    let kept: HashSet<String> = ["2/base".to_owned()].into_iter().collect();
    pictures.keep(&kept);
    assert_eq!(pictures.count(), 1);
    assert!(!pictures.current("1/base", &url, half));

    // Invalid URLs queue nothing.
    assert!(pictures.picture("x", "file:///a.pdf", half).is_null());
    assert!(
        pictures
            .picture("y", "image://pdfview/a.pdf?page=1&v=1&w=10&h=10", half)
            .is_null()
    );
    assert_eq!(pictures.pending(), 1);
}

#[test]
fn page_pictures_gone_while_drawing() {
    let env = TestEnv::new();
    let mut model = env.opened("/fixtures/wyklad.pdf", 800.0, 600.0, 1e6);
    model.drain_jobs();
    let url = model.page_url(1);
    let logical = model.page_rect(1).size();
    let size = IntSize::new(logical.width as i32, logical.height as i32);

    let jobs = {
        let mut pictures = PdfPagePictures::new(true);
        pictures.picture("1/base", &url, size);
        pictures.take_jobs()
    };
    assert_eq!(jobs.len(), 1);
    assert!(jobs[0].is_cancelled());
    assert!(jobs[0].clone().run(&env.pool).is_none());
}

#[test]
fn page_picture_ids() {
    assert_eq!(
        PdfPagePictures::id_of("image://pdfview/%2Fn%2Fa.pdf?page=2&v=1&w=10&h=20"),
        "%2Fn%2Fa.pdf?page=2&v=1&w=10&h=20"
    );
    assert_eq!(PdfPagePictures::id_of("image://drawing/x"), "");
}

#[test]
fn provider_ids() {
    let rows: &[(&str, &str, bool)] = &[
        (
            "a page",
            "%2Fnotatnik%2FWyk%C5%82ad.pdf?page=2&v=1-2&w=800.00&h=1131.00",
            true,
        ),
        (
            "decoded slashes",
            "/notatnik/Wykład ąę.pdf?page=1&v=x&w=10&h=10",
            true,
        ),
        (
            "a detail",
            "/n/a.pdf?page=1&v=x&w=1000&h=1400&clip=64,128,640,512",
            true,
        ),
        ("relative", "notatnik/a.pdf?page=1&v=x&w=10&h=10", false),
        (
            "parent folder",
            "/notatnik/../etc/a.pdf?page=1&v=x&w=10&h=10",
            false,
        ),
        ("not a PDF", "/notatnik/a.png?page=1&v=x&w=10&h=10", false),
        ("no page", "/notatnik/a.pdf?v=x&w=10&h=10", false),
        ("page 0", "/notatnik/a.pdf?page=0&v=x&w=10&h=10", false),
        (
            "not a number",
            "/notatnik/a.pdf?page=1&v=x&w=nan&h=10",
            false,
        ),
        ("infinite", "/notatnik/a.pdf?page=1&v=x&w=inf&h=10", false),
        ("negative", "/notatnik/a.pdf?page=1&v=x&w=-10&h=10", false),
        (
            "bad clip",
            "/notatnik/a.pdf?page=1&v=x&w=10&h=10&clip=1,2,3",
            false,
        ),
        (
            "empty clip",
            "/notatnik/a.pdf?page=1&v=x&w=10&h=10&clip=1,2,0,3",
            false,
        ),
        ("empty", "", false),
    ];
    for &(name, id, valid) in rows {
        assert_eq!(parse_picture_id(id).valid, valid, "{name}");
    }
}

#[test]
fn provider_pixels() {
    let page = parse_picture_id("/n/a.pdf?page=1&v=x&w=400&h=566");
    let (full, clip) = picture_pixels(&page, IntSize::new(800, 1132)).expect("page pixels");
    assert_eq!(full, IntSize::new(800, 1132));
    assert!(clip.is_null());

    let detail = parse_picture_id("/n/a.pdf?page=1&v=x&w=4000&h=5660&clip=640,1280,800,600");
    let (full, clip) = picture_pixels(&detail, IntSize::new(1600, 1200)).expect("detail pixels");
    assert_eq!(full, IntSize::new(8000, 11320));
    assert_eq!(clip, IntRect::new(1280, 2560, 1600, 1200));

    let huge = parse_picture_id("/n/a.pdf?page=1&v=x&w=40000&h=40000&clip=0,0,1000,1000");
    let (full, clip) = picture_pixels(&huge, IntSize::new(1000, 1000)).expect("clamped huge");
    assert_eq!(full.width, MAX_PDF_FULL_SIDE);
    assert!(clip.width < 1000);

    let big = parse_picture_id("/n/a.pdf?page=1&v=x&w=5000&h=5000");
    assert!(picture_pixels(&big, IntSize::new(5000, 5000)).is_none());
    assert!(picture_pixels(&PdfPictureRequest::default(), IntSize::new(10, 10)).is_none());
}

#[test]
fn pdf_search_and_text_helpers() {
    // Polish diacritics, case-insensitivity, whitespace collapse, soft hyphen, U+0002.
    let text = "Zażółć\u{00AD}  \n\tgę\u{0002}ślą JAŹŃ — żółw";
    let hits = find_pdf_text(text, "zazolc gesla", 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(
        pdf_match_spellings(text, &hits, 10),
        vec!["Zażółć\u{00AD}  \n\tgę\u{0002}ślą".to_owned()]
    );

    // Word selection with Polish hyphenated words.
    let phrase = "Flaga biało-czerwona i żółw!";
    let at_dash = phrase.find('-').unwrap();
    let word = pdf_word_at(phrase, at_dash);
    assert_eq!(&phrase[word.start..word.end()], "biało-czerwona");

    // Copy text cleans CRLF, soft hyphens, U+0002, control chars, trailing space.
    assert_eq!(
        pdf_copy_text("za\u{00AD}żółć\r\ngę\u{0002}ślą\x07\t  "),
        "zażółć\ngęślą"
    );

    // Clean title collapses whitespace/bidi overrides and truncates at 300 UTF-16 units.
    assert_eq!(
        pdf_clean_title("  Rozdział\u{202E}1\n\tżółw  "),
        "Rozdział 1 żółw"
    );
    let long_title = "ą".repeat(400);
    let cleaned = pdf_clean_title(&long_title);
    assert!(cleaned.ends_with('…'));
    assert_eq!(brulion_util::strings::utf16_len(&cleaned), 300);

    // Link URL guard.
    assert!(pdf_link_url_allowed("https://example.org/brulion?q=1"));
    assert!(pdf_link_url_allowed("http://example.org"));
    assert!(pdf_link_url_allowed("mailto:janusz@example.org"));
    assert!(!pdf_link_url_allowed("javascript:alert(1)"));
    assert!(!pdf_link_url_allowed("file:///etc/passwd"));
    assert!(!pdf_link_url_allowed("mailto:@example.org"));
    assert!(!pdf_link_url_allowed("https://example.org/a b"));
    assert!(!pdf_link_url_allowed(""));

    // Pixel/DPI math.
    let px = pdf_page_pixels(PdfPageLayout::DEFAULT_PAGE, 768);
    assert_eq!(px.height, 768);
    assert!((501..600).contains(&px.width));
    assert!(pdf_render_dpi(PdfPageLayout::DEFAULT_PAGE, px) > 60.0);
    assert_eq!(pdf_render_dpi(Size::default(), px), 0.0);

    // Range between points.
    let boxes = vec![
        Rect::new(10.0, 10.0, 10.0, 12.0),
        Rect::new(20.0, 10.0, 10.0, 12.0),
        Rect::new(30.0, 10.0, 10.0, 12.0),
    ];
    assert_eq!(
        pdf_range_between(&boxes, Point::new(11.0, 15.0), Point::new(39.0, 15.0)),
        PdfTextRange::new(0, 3)
    );
}
