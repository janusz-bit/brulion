mod common;

use std::collections::HashMap;
use std::rc::Rc;

use brulion_app_drawing::backdrops::{
    BackdropError, BackdropEvent, DrawingBackdrops, PreparedBackdrop, backdrop_name_of,
    encode_backdrop, prepare_backdrop_pdf_page, prepare_backdrop_picture,
};
use brulion_app_drawing::canvas::{LoadStatus, MouseButton, MouseButtons, SetBackdropStatus};
use brulion_app_drawing::host::{FakeBackdropHost, FakePdf, PdfInfo};
use brulion_app_drawing::render::Color;
use brulion_drawing::backdrop::{BACKDROP_MAX_PIXELS, MAX_BACKDROP_BYTES, valid_backdrop_image};
use brulion_drawing::geom::{Point, Rect, Size};
use brulion_drawing::model::{ElementType, PaperTheme, read_drawing};
use brulion_util::pixels::{Pixels, encoded_png, from_straight_rgba};

use common::{
    make_backdrop, make_canvas, mouse_click, mouse_event, mouse_stroke, solid_pixels, stroke_ids,
    strokes_file, stylus_path,
};

#[test]
fn backdrop_name_errors_and_encode_backdrop() {
    assert_eq!(
        backdrop_name_of("Załączniki/Fizyka – wykład 3.pdf"),
        "Fizyka – wykład 3"
    );
    assert_eq!(backdrop_name_of(r"C:\notatki\slajd.v2.png"), "slajd.v2");
    assert_eq!(backdrop_name_of("Załączniki/.hidden"), ".hidden");

    for err in [
        BackdropError::Unreadable,
        BackdropError::Format,
        BackdropError::Locked,
        BackdropError::Pdf,
        BackdropError::NoPdf,
    ] {
        assert_eq!(BackdropError::from_code(err.as_str()), Some(err));
    }
    assert!(BackdropError::from_code("unknown").is_none());

    // Null image encodes empty.
    assert!(
        encode_backdrop(&Pixels::default(), |_, _| None)
            .bytes
            .is_empty()
    );

    // Opaque image picks smaller JPEG when encoder yields fewer bytes than PNG.
    let opaque = solid_pixels(120, 80, Color::rgb(0x74, 0xc0, 0xfc));
    let jpeg_img = encode_backdrop(&opaque, |_, q| {
        assert_eq!(q, 85);
        Some(vec![0xff, 0xd8, 0xff, 0xd9])
    });
    assert_eq!(jpeg_img.mime_type, "image/jpeg");
    assert_eq!((jpeg_img.width, jpeg_img.height), (120, 80));

    // Transparent image stays PNG unless over MAX_BACKDROP_BYTES after shrinking.
    let transparent = solid_pixels(64, 64, Color::rgba(255, 0, 0, 128));
    let png_img = encode_backdrop(&transparent, |_, _| Some(vec![0xff, 0xd8, 0xff, 0xd9]));
    assert_eq!(png_img.mime_type, "image/png");
    assert!(valid_backdrop_image(&png_img));
}

#[test]
fn prepare_backdrop_picture_and_pdf_page() {
    let host = FakeBackdropHost::new("/vault");

    // 1) Small upright PNG kept byte-for-byte without re-encoding.
    let alpha_px = from_straight_rgba(
        32,
        32,
        (0..32 * 32)
            .flat_map(|i| {
                if i == 0 {
                    [255, 0, 0, 128]
                } else {
                    [0, 0, 0, 0]
                }
            })
            .collect(),
    );
    let alpha_png = encoded_png(&alpha_px);
    let alpha_abs = host.add_file("Załączniki/alpha.png", alpha_png.clone(), 100);
    let prepared = prepare_backdrop_picture(&host, &alpha_abs, "Załączniki/alpha.png");
    assert_eq!(prepared.error, None);
    assert_eq!(prepared.name, "alpha");
    assert_eq!(prepared.image.mime_type, "image/png");
    assert_eq!((prepared.image.width, prepared.image.height), (32, 32));
    assert_eq!(prepared.image.bytes, alpha_png);

    // 2) SVG rasterized at BACKDROP_MAX_PIXELS long side.
    let svg_bytes =
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"50\"><rect width=\"100\" height=\"50\" fill=\"#e03131\"/></svg>".to_vec();
    let svg_abs = host.add_file("Załączniki/wykres.svg", svg_bytes.clone(), 100);
    host.register_svg(
        svg_bytes,
        solid_pixels(2400, 1200, Color::rgb(0xe0, 0x31, 0x31)),
    );
    let prepared = prepare_backdrop_picture(&host, &svg_abs, "Załączniki/wykres.svg");
    assert_eq!(prepared.error, None);
    assert_eq!(
        (prepared.image.width, prepared.image.height),
        (BACKDROP_MAX_PIXELS, 1200)
    );
    assert!(prepared.image.bytes.len() <= MAX_BACKDROP_BYTES);

    // 3) Random bytes, empty file, missing file.
    let noise_abs = host.add_file("Załączniki/szum.png", vec![0x13, 0x37, 0xfe, 0x00], 100);
    assert_eq!(
        prepare_backdrop_picture(&host, &noise_abs, "Załączniki/szum.png").error,
        Some(BackdropError::Format)
    );
    let empty_abs = host.add_file("Załączniki/pusty.png", Vec::new(), 100);
    assert_eq!(
        prepare_backdrop_picture(&host, &empty_abs, "Załączniki/pusty.png").error,
        Some(BackdropError::Format)
    );
    assert_eq!(
        prepare_backdrop_picture(
            &host,
            "/vault/Załączniki/nie ma.png",
            "Załączniki/nie ma.png"
        )
        .error,
        Some(BackdropError::Unreadable)
    );

    // 4) PDF page preparation: valid, out of range, locked, missing, noPdf.
    let mut pages = HashMap::new();
    pages.insert(1, solid_pixels(1697, 2400, Color::rgb(255, 255, 255)));
    pages.insert(2, solid_pixels(2400, 1697, Color::rgb(255, 0, 0)));
    let pdf_abs = host.add_pdf(
        "Załączniki/Wykład ćwiczenia.pdf",
        FakePdf {
            info: PdfInfo {
                pages: 2,
                locked: false,
                first_page_points: Some(Size::new(595.0, 842.0)),
            },
            pages,
        },
        200,
    );
    let p2 = prepare_backdrop_pdf_page(&host, &pdf_abs, "Załączniki/Wykład ćwiczenia.pdf", 2);
    assert_eq!(p2.error, None);
    assert_eq!(p2.name, "Wykład ćwiczenia");
    assert_eq!(p2.source.page, 2);
    assert_eq!((p2.image.width, p2.image.height), (2400, 1697));
    assert_eq!(
        prepare_backdrop_pdf_page(&host, &pdf_abs, "Załączniki/Wykład ćwiczenia.pdf", 3).error,
        Some(BackdropError::Pdf)
    );

    let locked_abs = host.add_pdf(
        "Załączniki/haslo.pdf",
        FakePdf {
            info: PdfInfo {
                pages: -1,
                locked: true,
                first_page_points: None,
            },
            pages: HashMap::new(),
        },
        200,
    );
    assert_eq!(
        prepare_backdrop_pdf_page(&host, &locked_abs, "Załączniki/haslo.pdf", 1).error,
        Some(BackdropError::Locked)
    );
    assert_eq!(
        prepare_backdrop_pdf_page(
            &host,
            "/vault/Załączniki/brak.pdf",
            "Załączniki/brak.pdf",
            1
        )
        .error,
        Some(BackdropError::Unreadable)
    );
    host.set_pdf_available(false);
    assert_eq!(
        prepare_backdrop_pdf_page(&host, &pdf_abs, "Załączniki/Wykład ćwiczenia.pdf", 1).error,
        Some(BackdropError::NoPdf)
    );
}

#[test]
fn drawing_backdrops_jobs_page_helpers_and_browser_pick() {
    let host = Rc::new(FakeBackdropHost::new("/vault"));
    let yellow_png = encoded_png(&solid_pixels(120, 90, Color::rgb(255, 255, 0)));
    host.add_file("Załączniki/żółty.png", yellow_png, 500);
    let mut pdf_pages = HashMap::new();
    pdf_pages.insert(1, solid_pixels(1697, 2400, Color::rgb(255, 255, 255)));
    pdf_pages.insert(2, solid_pixels(2400, 1697, Color::rgb(255, 0, 0)));
    host.add_pdf(
        "Załączniki/wykład.pdf",
        FakePdf {
            info: PdfInfo {
                pages: 2,
                locked: false,
                first_page_points: Some(Size::new(595.0, 842.0)),
            },
            pages: pdf_pages,
        },
        700,
    );

    let mut backdrops = DrawingBackdrops::new(host.clone());
    assert!(backdrops.is_pdf("a/B.PDF"));
    assert!(!backdrops.is_pdf("a/b.png"));
    assert!(backdrops.name_filters()[0].contains("*.pdf"));
    assert!(!backdrops.error_text("unreadable").is_empty());
    assert_eq!(backdrops.error_text(""), "");
    assert!(!backdrops.error_text("somethingElse").is_empty());

    // Page range & picker helpers.
    assert_eq!(backdrops.parse_pages("3–1, 7", 10), vec![1, 2, 3, 7]);
    assert_eq!(backdrops.format_pages(&[1, 2, 3, 7]), "1-3, 7");
    assert_eq!(
        backdrops.sorted_pages(&[7, 2, 9, 2, 1]),
        vec![1, 2, 2, 7, 9]
    );
    assert_eq!(backdrops.sorted_pages(&[]), Vec::<i32>::new());
    assert_eq!(backdrops.toggled_page(&[3, 1], 2), vec![1, 2, 3]);
    assert_eq!(backdrops.toggled_page(&[1, 2, 3], 2), vec![1, 3]);
    assert_eq!(backdrops.toggled_page(&[], 5), vec![5]);
    assert_eq!(backdrops.all_pages(4), vec![1, 2, 3, 4]);
    assert!(backdrops.all_pages(0).is_empty());
    assert!(backdrops.all_pages(-3).is_empty());

    // Picture job.
    let job = backdrops.prepare("Załączniki/żółty.png", &[], false);
    assert!(job > 0);
    assert!(backdrops.has_pending_jobs());
    backdrops.run_job(job);
    assert!(!backdrops.has_pending_jobs());
    let events = backdrops.take_events();
    assert_eq!(
        events[0],
        BackdropEvent::Progress {
            job,
            done: 1,
            total: 1,
        }
    );
    match &events[1] {
        BackdropEvent::Finished {
            job: j,
            items,
            cancelled,
        } => {
            assert_eq!(*j, job);
            assert!(!cancelled);
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].error, None);
            assert_eq!(items[0].image.width, 120);
            assert_eq!(items[0].name, "żółty");
        }
        other => panic!("expected Finished, got {other:?}"),
    }

    // Missing file job produces an item with BackdropError::Unreadable.
    let miss = backdrops.prepare("Załączniki/nie ma.png", &[], false);
    backdrops.run_job(miss);
    let events = backdrops.take_events();
    match events.last().unwrap() {
        BackdropEvent::Finished { items, .. } => {
            assert_eq!(items[0].error, Some(BackdropError::Unreadable));
        }
        other => panic!("expected Finished, got {other:?}"),
    }

    // PDF info & page URL.
    let info = backdrops.pdf_info("Załączniki/wykład.pdf");
    assert_eq!(info.pages, 2);
    assert!(info.error.is_empty());
    assert_eq!((info.width, info.height), (595.0, 842.0));
    assert!(
        backdrops
            .page_url("Załączniki/wykład.pdf", 2)
            .starts_with("image://pdfpage/")
    );
    assert!(backdrops.pdf_info("Załączniki/nie ma.pdf").pages < 0);

    // Cancel before running finishes immediately as cancelled with 0 items.
    let two = backdrops.prepare("Załączniki/wykład.pdf", &[2, 1, 2, -4], false);
    backdrops.cancel(two);
    backdrops.run_job(two);
    match backdrops.take_events().last().unwrap() {
        BackdropEvent::Finished {
            items, cancelled, ..
        } => {
            assert!(*cancelled);
            assert!(items.is_empty());
        }
        other => panic!("expected cancelled Finished, got {other:?}"),
    }

    // Multi-page PDF job with drawings = true embeds SVG and drops raw bytes, preserving order & deduping.
    let pdf_job = backdrops.prepare("Załączniki/wykład.pdf", &[2, 1, 2], true);
    backdrops.run_all_jobs();
    let events = backdrops.take_events();
    match events.last().unwrap() {
        BackdropEvent::Finished {
            job: j,
            items,
            cancelled,
        } => {
            assert_eq!(*j, pdf_job);
            assert!(!cancelled);
            assert_eq!(items.len(), 2);
            assert_eq!(items[0].source.page, 2);
            assert_eq!(items[1].source.page, 1);
            assert_eq!(items[1].image.height, 2400);
            assert!(items[0].image.bytes.is_empty());
            let svg = items[0].svg.as_ref().expect("svg generated");
            assert!(read_drawing(svg).is_ok());
        }
        other => panic!("expected Finished, got {other:?}"),
    }

    // Browser pick: unsupported by default, supported when enabled.
    assert_eq!(backdrops.pick_in_browser(), 0);
    backdrops.set_browser_pick_supported(true);
    let pick = backdrops.pick_in_browser();
    assert_eq!(pick, 1);
    backdrops.complete_browser_pick(pick, Some(("foto.png", b"png-bytes")));
    assert_eq!(
        backdrops.take_events(),
        vec![BackdropEvent::Picked {
            pick: 1,
            path: "Załączniki/foto.png".to_owned(),
        }]
    );
    let pick2 = backdrops.pick_in_browser();
    backdrops.complete_browser_pick(pick2, Some(("empty.png", b"")));
    assert_eq!(
        backdrops.take_events(),
        vec![BackdropEvent::PickFailed {
            pick: 2,
            name: "empty.png".to_owned(),
        }]
    );
    let pick3 = backdrops.pick_in_browser();
    backdrops.complete_browser_pick(pick3, None);
    assert!(backdrops.take_events().is_empty());

    // PDF unavailable mode.
    host.set_pdf_available(false);
    assert_eq!(backdrops.pdf_info("Załączniki/wykład.pdf").pages, -1);
    assert!(!backdrops.name_filters()[0].contains("*.pdf"));
    assert!(backdrops.page_url("Załączniki/wykład.pdf", 1).is_empty());
}

#[test]
fn canvas_backdrop_under_ink_locked_dark_undo_pruning_and_merge() {
    // Backdrop under ink, locked against eraser/lasso/select-all/nudge/reorder.
    let (mut canvas, host) = make_canvas();
    let (bp, px) = make_backdrop(
        Color::rgb(0x2f, 0x9e, 0x44),
        400,
        300,
        "Załączniki/slajd.png",
        0,
    );
    host.register_picture(bp.image.bytes.clone(), px);
    assert_eq!(canvas.set_backdrop(&bp), SetBackdropStatus::Ok);
    assert!(canvas.has_backdrop());
    assert_eq!(canvas.backdrop_path(), "Załączniki/slajd.png");
    assert_eq!(canvas.backdrop_page(), 0);
    assert_eq!(canvas.content_bounds(), Rect::new(0.0, 0.0, 1200.0, 900.0));

    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 400.0),
        Point::new(300.0, 400.0),
        12,
        MouseButton::Left,
    );
    assert_eq!(canvas.stroke_count(), 2);
    assert_eq!(
        canvas.current_drawing().strokes[0].r#type,
        ElementType::Image
    );
    let backdrop_id = canvas.current_drawing().strokes[0].id.clone();
    let stroke_id = canvas.current_drawing().strokes[1].id.clone();

    canvas.set_tool("eraser");
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 150.0),
        Point::new(500.0, 200.0),
        12,
        MouseButton::Left,
    );
    assert_eq!(canvas.stroke_count(), 2);

    canvas.set_zoom(0.5);
    canvas.set_center_x(600.0);
    canvas.set_center_y(450.0);
    canvas.set_tool("select");
    stylus_path(
        &mut canvas,
        &[
            Point::new(20.0, 20.0),
            Point::new(780.0, 20.0),
            Point::new(780.0, 580.0),
            Point::new(20.0, 580.0),
            Point::new(20.0, 30.0),
        ],
    );
    assert_eq!(canvas.selection(), vec![stroke_id.clone()]);
    canvas.clear_selection();
    mouse_click(&mut canvas, Point::new(600.0, 200.0));
    assert_eq!(canvas.selection_count(), 0);
    canvas.select_all();
    assert_eq!(canvas.selection(), vec![stroke_id]);
    canvas.reorder_selection("back");
    assert_eq!(stroke_ids(&canvas)[0], backdrop_id);
    canvas.nudge_selection(10.0, 0.0);
    assert_eq!(
        canvas.current_drawing().strokes[0].r#box.top_left(),
        Point::new(0.0, 0.0)
    );

    // Set, replace, remove, undo/redo, invalid and busy rejections.
    let (mut canvas, _) = make_canvas();
    let (bp1, _) = make_backdrop(
        Color::rgb(255, 0, 0),
        400,
        300,
        "Załączniki/Fizyka – wykład 3.pdf",
        3,
    );
    let (bp2, _) = make_backdrop(
        Color::rgb(0x2f, 0x6f, 0xdd),
        300,
        400,
        "Załączniki/Fizyka – wykład 3.pdf",
        4,
    );
    assert_eq!(canvas.set_backdrop(&bp1), SetBackdropStatus::Ok);
    assert_eq!(canvas.backdrop_page(), 3);
    let first = canvas.current_drawing().strokes[0].clone();
    canvas.undo();
    assert!(!canvas.has_backdrop());
    canvas.redo();
    assert!(canvas.has_backdrop());
    let redone_v = canvas.current_drawing().strokes[0].version;
    assert!(redone_v > first.version);

    assert_eq!(canvas.set_backdrop(&bp2), SetBackdropStatus::Ok);
    let second = canvas.current_drawing().strokes[0].clone();
    assert_eq!(canvas.stroke_count(), 1);
    assert_eq!(second.id, first.id);
    assert_eq!(second.version, redone_v + 1);
    assert_ne!(second.file_id, first.file_id);
    assert_eq!(second.r#box, Rect::new(0.0, 0.0, 900.0, 1200.0));
    canvas.undo();
    assert_eq!(canvas.current_drawing().strokes[0].file_id, first.file_id);
    assert_eq!(canvas.backdrop_page(), 3);
    canvas.redo();
    canvas.remove_backdrop();
    assert!(!canvas.has_backdrop());
    canvas.undo();
    assert_eq!(canvas.current_drawing().strokes[0].file_id, second.file_id);

    let svg = canvas.svg();
    assert_eq!(canvas.load(&svg), LoadStatus::Ok);
    assert_eq!(canvas.backdrop_path(), "Załączniki/Fizyka – wykład 3.pdf");
    assert_eq!(canvas.backdrop_page(), 4);

    // Invalid and busy checks.
    assert_eq!(
        canvas.set_backdrop(&PreparedBackdrop::default()),
        SetBackdropStatus::Invalid
    );
    let mut bad = bp1.clone();
    bad.image.mime_type = "text/html".to_owned();
    assert_eq!(canvas.set_backdrop(&bad), SetBackdropStatus::Invalid);
    assert!(!canvas.modified());

    canvas.mouse_press(&mouse_event(
        Point::new(100.0, 100.0),
        MouseButton::Left,
        MouseButtons::left(),
    ));
    canvas.mouse_move(&mouse_event(
        Point::new(150.0, 120.0),
        MouseButton::None,
        MouseButtons::left(),
    ));
    assert!(canvas.busy());
    assert_eq!(canvas.set_backdrop(&bp1), SetBackdropStatus::Busy);
    canvas.mouse_release(&mouse_event(
        Point::new(160.0, 130.0),
        MouseButton::Left,
        MouseButtons::none(),
    ));
    assert_eq!(canvas.set_backdrop(&bp1), SetBackdropStatus::Ok);

    // Replaced backdrops in dark mode prune cached decoded & dark pictures (kept_pictures <= 3).
    let (mut canvas, host) = make_canvas();
    canvas.set_theme("dark");
    let palette = [
        Color::rgb(255, 0, 0),
        Color::rgb(0x2f, 0x6f, 0xdd),
        Color::rgb(0x2b, 0x8a, 0x3e),
        Color::rgb(0xf5, 0x9f, 0x00),
        Color::rgb(0xae, 0x3e, 0xc9),
        Color::rgb(0xe8, 0x59, 0x0c),
        Color::rgb(0x0c, 0x85, 0x99),
        Color::rgb(255, 255, 255),
    ];
    for (i, color) in palette.into_iter().enumerate() {
        let (bp, px) = make_backdrop(color, 16, 12, "Załączniki/wykład.pdf", (i + 1) as i32);
        host.register_picture(bp.image.bytes.clone(), px);
        assert_eq!(canvas.set_backdrop(&bp), SetBackdropStatus::Ok);
        let _ = canvas.prepare_snapshot(1.0);
        let dark_svg = canvas.svg();
        assert!(!dark_svg.is_empty());
        assert!(canvas.kept_pictures() <= 3);
        let back = read_drawing(&dark_svg).unwrap();
        assert_eq!(back.theme, PaperTheme::Dark);
    }
    canvas.remove_backdrop();
    let _ = canvas.prepare_snapshot(1.0);
    assert_eq!(canvas.kept_pictures(), 0);

    // Backdrop merge with external stroke.
    let (mut canvas, _) = make_canvas();
    assert_eq!(canvas.load(&strokes_file(&["a"], "plain")), LoadStatus::Ok);
    assert_eq!(canvas.set_backdrop(&bp1), SetBackdropStatus::Ok);
    assert!(canvas.take_external(&strokes_file(&["a", "c"], "plain")));
    assert!(canvas.has_backdrop());
    assert_eq!(canvas.stroke_count(), 3);
    assert_eq!(&stroke_ids(&canvas)[1..], &["a", "c"]);
    let saved = canvas.file_bytes();
    canvas.mark_saved(&saved);
    assert!(canvas.take_external(&strokes_file(&["a", "c"], "plain")));
    assert!(!canvas.has_backdrop());
}
