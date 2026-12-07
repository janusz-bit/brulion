//! Property tests for `brulion-app-pdf`: layout geometry and zoom anchoring, picture ID parsing
//! and pixel bounds, PDF text/search UTF-8 safety, PNG `tEXt` metadata round-trips, and
//! visible-page range transitions.

use brulion_app_pdf::{
    IntSize, MAX_PDF_CLIP_PIXELS, MAX_PDF_FULL_SIDE, MAX_PDF_TITLE_LENGTH, PdfPageLayout,
    encode_png_with_text, find_pdf_text, parse_picture_id, pdf_clean_title, pdf_copy_text,
    pdf_link_url_allowed, pdf_word_at, picture_pixels, read_png_meta,
};
use brulion_qt::geom::{Point, Size};
use brulion_util::pixels::Pixels;
use brulion_util::strings::utf16_len;
use proptest::prelude::*;

fn page_size_strategy() -> impl Strategy<Value = Size> {
    prop_oneof![
        (10.0..2000.0, 10.0..2000.0).prop_map(|(w, h)| Size::new(w, h)),
        Just(Size::new(0.0, 0.0)),
        Just(Size::new(-10.0, 500.0)),
        Just(Size::new(f64::NAN, 800.0)),
        Just(Size::new(f64::INFINITY, 800.0)),
        Just(Size::new(1e6, 0.01)),
        Just(Size::new(0.01, 1e6)),
    ]
}

proptest! {
    #[test]
    fn layout_invariants_and_anchors(
        sizes in proptest::collection::vec(page_size_strategy(), 1..40),
        viewport_w in 100.0..2000.0,
        margin in 0.0..50.0,
        gap in 0.0..30.0,
        scale in 0.2..6.0,
        two_pages in any::<bool>(),
        cover_alone in any::<bool>(),
    ) {
        let mut layout = PdfPageLayout::new();
        layout.set_pages(&sizes);
        layout.set_geometry(viewport_w, margin, gap, 1e6);
        layout.set_spread(two_pages, cover_alone);
        layout.set_scale(scale);

        let content = layout.content_size();
        prop_assert!(content.width.is_finite() && content.width >= viewport_w);
        prop_assert!(content.height.is_finite() && content.height > 0.0);

        let mut prev_row = None;
        let mut prev_top = f64::NEG_INFINITY;
        for i in 0..layout.count() {
            let r = layout.rect(i);
            prop_assert!(r.x.is_finite() && r.y.is_finite());
            prop_assert!(r.width().is_finite() && r.width() > 0.0);
            prop_assert!(r.height().is_finite() && r.height() > 0.0);
            prop_assert!(r.left() >= -1e-6 && r.right() <= content.width + 1e-6);
            prop_assert!(r.top() >= -1e-6 && r.bottom() <= content.height + 1e-6);

            let row = layout.row_of(i).unwrap();
            if prev_row != Some(row) {
                prop_assert!(r.top() >= prev_top - 1e-6);
                prev_top = r.top();
                prev_row = Some(row);
            }

            // Anchor round-trip on the centre of every page.
            let center = r.center();
            let anchor = layout.anchor_at(center);
            prop_assert_eq!(anchor.index, Some(i));
            let back = layout.point_of(anchor);
            prop_assert!((back.x - center.x).abs() < 1e-6);
            prop_assert!((back.y - center.y).abs() < 1e-6);
        }

        // Full vertical range covers all pages.
        prop_assert_eq!(
            layout.range(0.0, content.height),
            Some((0, layout.count() - 1))
        );
    }

    #[test]
    fn picture_id_never_panics_and_respects_bounds(
        id in ".{0,120}",
        req_w in -100i32..20_000,
        req_h in -100i32..20_000,
    ) {
        let req = parse_picture_id(&id);
        if let Some((full, clip)) = picture_pixels(&req, IntSize::new(req_w, req_h)) {
            prop_assert!(req.valid);
            prop_assert!((1..=MAX_PDF_FULL_SIDE).contains(&full.width));
            prop_assert!((1..=MAX_PDF_FULL_SIDE).contains(&full.height));
            let drawn = if clip.is_empty() { full } else { clip.size() };
            prop_assert!(drawn.area() <= MAX_PDF_CLIP_PIXELS);
        }
    }

    #[test]
    fn pdf_text_helpers_stay_utf8_safe(
        text in "([a-zA-Z0-9ąęćłńóśźżĄĘĆŁŃÓŚŹŻ \\t\\r\\n\\u{00AD}\\u{0002}\\u{202E}😀-]{0,80})",
        query in "([a-zA-Z0-9ąęćłńóśźż ]{0,20})",
        idx in 0usize..120,
    ) {
        let hits = find_pdf_text(&text, &query, 50);
        let mut last_end = 0;
        for h in hits {
            prop_assert!(h.start >= last_end);
            prop_assert!(h.end() <= text.len());
            prop_assert!(text.is_char_boundary(h.start));
            prop_assert!(text.is_char_boundary(h.end()));
            last_end = h.end();
        }
        let word = pdf_word_at(&text, idx);
        prop_assert!(word.end() <= text.len());
        prop_assert!(text.is_char_boundary(word.start));
        prop_assert!(text.is_char_boundary(word.end()));

        let cleaned = pdf_clean_title(&text);
        prop_assert!(utf16_len(&cleaned) <= MAX_PDF_TITLE_LENGTH);

        let copied = pdf_copy_text(&text);
        prop_assert!(!copied.contains('\r'));
        let soft_hyphen = '\u{00AD}';
        prop_assert!(!copied.contains(soft_hyphen));

        let _ = pdf_link_url_allowed(&text);
    }

    #[test]
    fn png_meta_round_trips_and_rejects_truncations(
        w in 1u32..32,
        h in 1u32..32,
        pages in 1i32..1000,
        cut in 0usize..64,
    ) {
        let pixels = Pixels {
            width: w,
            height: h,
            rgba: vec![200u8; (w * h * 4) as usize],
        };
        let p_str = pages.to_string();
        let bytes = encode_png_with_text(
            &pixels,
            &[("Brulion-Pages", &p_str), ("Brulion-PageWidth", "595.28")],
        );
        let meta = read_png_meta(&bytes).expect("valid encoded png");
        prop_assert_eq!(meta.width, w);
        prop_assert_eq!(meta.height, h);
        prop_assert_eq!(meta.texts.get("Brulion-Pages").map(String::as_str), Some(p_str.as_str()));
        prop_assert_eq!(meta.texts.get("Brulion-PageWidth").map(String::as_str), Some("595.28"));

        // Any strict prefix is rejected cleanly without panicking.
        let prefix_len = cut.min(bytes.len().saturating_sub(1));
        prop_assert!(read_png_meta(&bytes[..prefix_len]).is_none());
    }

    #[test]
    fn random_anchor_point_never_panics(
        x in -5000.0..5000.0,
        y in -5000.0..5000.0,
    ) {
        let mut layout = PdfPageLayout::new();
        layout.set_pages(&[Size::new(595.0, 842.0), Size::new(842.0, 595.0)]);
        layout.set_geometry(800.0, 16.0, 12.0, 1e6);
        layout.set_spread(true, false);
        let a = layout.anchor_at(Point::new(x, y));
        let p = layout.point_of(a);
        prop_assert!(p.x.is_finite() && p.y.is_finite());
    }
}
