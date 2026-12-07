//! Property tests for `brulion-app-qr`.

use brulion_app_qr::{QrCodeView, QrShare, ShareState, picture, pixels_per_module};
use brulion_qr::{MAX_BYTES, MAX_CODES, QUIET_ZONE, encode};
use proptest::prelude::*;

proptest! {
    #[test]
    fn share_parts_join_back_to_text(
        body in "[a-zA-Z0-9 ąćęłńóśźżĄĆĘŁŃÓŚŹŻ\\-\\n]{0,4000}",
        title in "[a-zA-Z0-9 ąćęłńóśźż]{0,40}",
        plain in any::<bool>(),
        with_title in any::<bool>(),
    ) {
        let mut share = QrShare::new();
        share.set_title(&title);
        share.set_plain_text(plain);
        share.set_with_title(with_title);
        share.set_markdown(&body);

        match share.state() {
            ShareState::Empty => {
                prop_assert_eq!(share.count(), 0);
                prop_assert_eq!(share.codes_needed(), 0);
                prop_assert_eq!(share.part_text(), "");
                prop_assert_eq!(share.index(), 0);
            }
            ShareState::Ok => {
                prop_assert!(share.count() >= 1 && share.count() <= MAX_CODES);
                prop_assert_eq!(share.codes_needed(), share.count());
                let mut joined = String::new();
                for i in 0..share.count() {
                    share.set_index(i as i32);
                    prop_assert_eq!(share.index(), i);
                    prop_assert!(share.part_text().len() <= MAX_BYTES);
                    prop_assert!(encode(share.part_text()).is_some());
                    joined.push_str(share.part_text());
                }
                prop_assert_eq!(joined, share.text());
            }
            ShareState::TooLong => {
                prop_assert_eq!(share.count(), 0);
                prop_assert!(share.codes_needed() > MAX_CODES);
                prop_assert_eq!(share.part_text(), "");
            }
        }
    }

    #[test]
    fn pixels_per_module_monotonic_and_positive(
        modules in 21i32..=177,
        side1 in 0.0f64..2000.0,
        delta in 0.0f64..1000.0,
        dpr in 0.5f64..4.0,
    ) {
        let p1 = pixels_per_module(modules, side1, dpr);
        let p2 = pixels_per_module(modules, side1 + delta, dpr);
        prop_assert!(p1 >= 1);
        prop_assert!(p2 >= p1);
    }

    #[test]
    fn view_picture_and_paint_dimensions_consistent(
        text in "[a-zA-Z0-9 ąćęłńóśźż]{1,120}",
        width in 120i32..600,
        height in 120i32..600,
        scale in 1i32..=4,
    ) {
        let code = encode(&text).expect("short text encodes");
        let pic = picture(&code, scale).expect("picture");
        let expected_side = (code.size + 2 * QUIET_ZONE) * scale;
        prop_assert_eq!(pic.width, expected_side);
        prop_assert_eq!(pic.height, expected_side);
        prop_assert_eq!(pic.pixels.len(), (expected_side as usize) * (expected_side as usize));
        // Every pixel on the outer border is part of the white quiet zone.
        for x in 0..pic.width {
            prop_assert_eq!(pic.pixel(x, 0), 255);
            prop_assert_eq!(pic.pixel(x, pic.height - 1), 255);
        }

        let mut view = QrCodeView::new();
        view.set_size(f64::from(width), f64::from(height));
        view.set_text(&text);
        let plan = view.paint_plan().expect("plan");
        prop_assert_eq!(plan.background.width, (code.size + 2 * QUIET_ZONE) * view.module_pixels());
        prop_assert_eq!(plan.background.height, plan.background.width);
        // Every dark run lies strictly inside the code area (inside the quiet zone).
        let q = QUIET_ZONE * view.module_pixels();
        for run in &plan.dark_runs {
            prop_assert!(run.x >= plan.background.x + q);
            prop_assert!(run.y >= plan.background.y + q);
            prop_assert!(run.x + run.width <= plan.background.x + plan.background.width - q);
            prop_assert!(run.y + run.height <= plan.background.y + plan.background.height - q);
            prop_assert_eq!(run.height, view.module_pixels());
        }
    }
}
