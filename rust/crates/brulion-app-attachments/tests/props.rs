//! Property tests (`proptest`) for `brulion-app-attachments`.

use std::collections::HashSet;

use brulion_app_attachments::settings::toggle_language;
use brulion_app_attachments::*;
use brulion_attachments::{Kind, Page, PageSource, Record, Word};
use brulion_qt::geom::{Rect, Size};
use proptest::prelude::*;

fn arb_unit_rect() -> impl Strategy<Value = Rect> {
    (0.0f64..=0.8, 0.0f64..=0.8, 0.01f64..=0.2, 0.01f64..=0.2)
        .prop_map(|(x, y, w, h)| Rect::new(x, y, w, h))
}

fn arb_kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        Just(Kind::Pdf),
        Just(Kind::Picture),
        Just(Kind::Docx),
        Just(Kind::Pptx),
        Just(Kind::Odt),
        Just(Kind::Epub),
        Just(Kind::Doc),
        Just(Kind::Ppt),
        Just(Kind::Rtf),
    ]
}

proptest! {
    #[test]
    fn oriented_box_stays_normalized_within_unit_square_and_preserves_area(
        r in arb_unit_rect(),
        bits in 0u32..8u32,
    ) {
        let t = ImageTransformation::from_bits(bits);
        let out = oriented_box(r, t);
        prop_assert!(out.width() >= 0.0 && out.height() >= 0.0);
        prop_assert!(out.left() >= -1e-9 && out.top() >= -1e-9);
        prop_assert!(out.right() <= 1.0 + 1e-9 && out.bottom() <= 1.0 + 1e-9);
        let area_in = r.width() * r.height();
        let area_out = out.width() * out.height();
        prop_assert!((area_in - area_out).abs() < 1e-9);
    }

    #[test]
    fn oriented_box_group_identities(r in arb_unit_rect()) {
        // Mirror, Flip, Rotate180 are involutions; 4× Rotate90 is identity.
        for inv in [
            ImageTransformation::MIRROR,
            ImageTransformation::FLIP,
            ImageTransformation::ROTATE_180,
        ] {
            let back = oriented_box(oriented_box(r, inv), inv);
            prop_assert!((back.left() - r.left()).abs() < 1e-9);
            prop_assert!((back.top() - r.top()).abs() < 1e-9);
            prop_assert!((back.width() - r.width()).abs() < 1e-9);
            prop_assert!((back.height() - r.height()).abs() < 1e-9);
        }
        let mut cur = r;
        for _ in 0..4 {
            cur = oriented_box(cur, ImageTransformation::ROTATE_90);
        }
        prop_assert!((cur.left() - r.left()).abs() < 1e-9);
        prop_assert!((cur.top() - r.top()).abs() < 1e-9);
        prop_assert!((cur.width() - r.width()).abs() < 1e-9);
        prop_assert!((cur.height() - r.height()).abs() < 1e-9);
    }

    #[test]
    fn upgraded_record_is_idempotent(
        kind in arb_kind(),
        extractor in 0u32..=5u32,
        r in arb_unit_rect(),
        bits in 0u32..8u32,
    ) {
        let t = ImageTransformation::from_bits(bits);
        let rec = Record {
            kind,
            extractor,
            page_count: 1,
            pages: vec![Page {
                source: PageSource::Ocr,
                text: "żółw".to_owned(),
                ocr_languages: "pol".to_owned(),
                words: vec![Word {
                    start: 0,
                    length: 4,
                    bounds: r,
                }],
            }],
            ..Record::default()
        };
        let once = upgraded_record(rec, t);
        let twice = upgraded_record(once.clone(), t);
        prop_assert_eq!(once, twice);
    }

    #[test]
    fn ocr_page_pixels_clamps_long_side(
        w in 0.1f64..20_000.0,
        h in 0.1f64..20_000.0,
    ) {
        let px = ocr_page_pixels(Size::new(w, h));
        prop_assert!(!px.is_empty());
        let long = px.width.max(px.height);
        prop_assert!((1000..=4200).contains(&long));
        prop_assert!(px.width >= 1 && px.height >= 1);
    }

    #[test]
    fn find_pdf_text_ranges_are_bounded_and_non_overlapping(
        text in "[a-zA-Z0-9ąćęłńóśźżĄĆĘŁŃÓŚŹŻ \n\t\u{00AD}😀]{0,120}",
        query in "[a-zA-Z0-9ąćęłńóśźż \n]{0,20}",
        max_hits in 0usize..15,
    ) {
        let ranges = find_pdf_text(&text, &query, max_hits);
        let units = brulion_util::strings::utf16_len(&text);
        prop_assert!(ranges.len() <= max_hits);
        let mut prev_end = 0usize;
        for r in &ranges {
            prop_assert!(r.length > 0);
            prop_assert!(r.start >= prev_end);
            prop_assert!(r.start + r.length <= units);
            prev_end = r.start + r.length;
        }
        let boxes: Vec<Rect> = (0..units)
            .map(|i| Rect::new(i as f64 * 0.01, 0.1, 0.01, 0.05))
            .collect();
        for &r in &ranges {
            let rects = pdf_range_rects(&boxes, r);
            prop_assert!(!rects.is_empty());
            for rect in rects {
                prop_assert!(pdf_usable_box(&rect));
            }
        }
    }

    #[test]
    fn page_cache_never_exceeds_budget(
        ops in prop::collection::vec((0u8..4, 0usize..12, 1usize..5, 0usize..9000), 0..60),
    ) {
        let mut cache = PageCache::new(16);
        for (op, path_id, page_no, len) in ops {
            let path = format!("p{path_id}.pdf");
            match op {
                0 => {
                    let page = Page {
                        source: PageSource::TextLayer,
                        text: "a".repeat(len),
                        ..Page::default()
                    };
                    cache.insert(path, page_no, page);
                }
                1 => {
                    let _ = cache.get(&path, page_no);
                }
                2 => cache.remove(&path, page_no),
                _ => cache.remove_path(&path),
            }
            prop_assert!(cache.total_cost() <= cache.max_cost());
        }
    }

    #[test]
    fn prune_plan_never_removes_used_records(
        items in prop::collection::vec((1i64..1000, 0i64..100, any::<bool>()), 0..30),
        cap in 0i64..5000,
    ) {
        let mut records = Vec::new();
        let mut used = HashSet::new();
        for (i, (size, mtime, is_used)) in items.into_iter().enumerate() {
            let name = format!("r{i:03}.bat");
            if is_used {
                used.insert(name.clone());
            }
            records.push(CacheFileInfo {
                name,
                size,
                modified_ms: mtime,
            });
        }
        let removed = select_records_to_prune(&records, &used, cap);
        let removed_set: HashSet<&str> = removed.iter().map(String::as_str).collect();
        for u in &used {
            prop_assert!(!removed_set.contains(u.as_str()));
        }
        let remaining_unused: i64 = records
            .iter()
            .filter(|r| !used.contains(&r.name) && !removed_set.contains(r.name.as_str()))
            .map(|r| r.size)
            .sum();
        let remaining_total: i64 = records
            .iter()
            .filter(|r| !removed_set.contains(r.name.as_str()))
            .map(|r| r.size)
            .sum();
        if remaining_unused > 0 {
            prop_assert!(remaining_total <= cap);
        }
    }

    #[test]
    fn ocr_languages_for_returns_unique_subset_of_installed(
        setting in prop_oneof![
            Just("auto".to_owned()),
            Just(String::new()),
            Just("pol+eng".to_owned()),
            Just("pl, de + fr".to_owned()),
            "[a-z,+ ]{0,20}",
        ],
        ui in prop_oneof![Just("pl"), Just("en"), Just("de"), Just("fr"), Just("xx")],
        installed in prop::collection::vec(
            prop_oneof![Just("pol"), Just("eng"), Just("deu"), Just("fra"), Just("ces")],
            0..5,
        ),
    ) {
        let installed: Vec<String> = installed.into_iter().map(str::to_owned).collect();
        let out = ocr_languages_for(&setting, ui, &installed);
        let mut seen = HashSet::new();
        for code in out.split('+').filter(|s| !s.is_empty()) {
            prop_assert!(installed.iter().any(|x| x == code));
            prop_assert!(seen.insert(code.to_owned()));
        }
    }

    #[test]
    fn toggle_language_adds_and_removes_cleanly(
        code in prop_oneof![Just("pol"), Just("eng"), Just("deu")],
    ) {
        let on = toggle_language("auto", "", code, true);
        prop_assert_eq!(&on, code);
        let off = toggle_language(&on, &on, code, false);
        prop_assert_eq!(off, "auto");
    }
}
