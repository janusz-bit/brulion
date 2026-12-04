//! Property tests: LZ-String round-trips any units; outlines of any points stay finite and their
//! paths well formed; dark colours are colours.

use brulion_drawing::lzstring::*;
use brulion_drawing::palette::*;
use brulion_drawing::*;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn lz_round_trips(units in prop::collection::vec(any::<u16>(), 0..300)) {
        let b64 = compress_to_base64_units(&units);
        prop_assert_eq!(b64.len() % 4, 0);
        prop_assert_eq!(decompress_from_base64_units(&b64, MAX_SCENE_BYTES), Some(units));
    }

    #[test]
    fn lz_takes_anything(text in "\\PC{0,60}", max in 0usize..100) {
        let _ = decompress_from_base64(&text, max);
    }

    #[test]
    fn outlines_stay_finite(points in prop::collection::vec((-1e4f64..1e4, -1e4f64..1e4, -1.0f64..2.0), 0..60),
                            width in 0.0f64..10.0, simulate in any::<bool>(), last in any::<bool>()) {
        let points: Vec<StrokePoint> = points.into_iter().map(|(x, y, pressure)| StrokePoint { x, y, pressure }).collect();
        let outline = stroke_outline(&points, &outline_options(width, simulate, last));
        prop_assert!(outline.iter().all(|p| p.0.is_finite() && p.1.is_finite()));
        let d = outline_to_svg_path(&outline, 0.0, 0.0);
        prop_assert!(d.is_empty() || (d.starts_with('M') && d.ends_with(" Z")));
    }

    #[test]
    fn dark_colors_are_colors(r in 0i32..256, g in 0i32..256, b in 0i32..256, a in 0i32..256) {
        let dark = dark_rgba(Rgba::new(r, g, b, a));
        prop_assert!((0..256).contains(&dark.r) && (0..256).contains(&dark.g) && (0..256).contains(&dark.b));
        prop_assert_eq!(dark.a, a);
        prop_assert_eq!(parse_color(&color_name(dark)), Some(dark));
    }
}
