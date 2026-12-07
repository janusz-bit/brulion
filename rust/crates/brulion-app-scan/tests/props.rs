//! Property tests for `brulion-app-scan`.

use std::rc::Rc;

use brulion_app_scan::{
    FakeScanHost, ScanSession, folder_of, local_file_url, local_path, rgb_to_rgba, rgba_over_white,
    rotate_ccw_90, rotate_cw_90, shrink_rgb,
};
use brulion_docscan::{Rgb, rgb};
use proptest::prelude::*;

proptest! {
    #[test]
    fn folder_of_rejects_traversal_and_separators(id in "[a-zA-Z0-9._/\\\\-]{0,24}") {
        let root = "/cache/scan";
        let out = folder_of(root, &id);
        let invalid = id.is_empty() || id.contains('/') || id.contains('\\') || id.starts_with('.');
        if invalid {
            prop_assert!(out.is_empty());
        } else {
            prop_assert_eq!(out, format!("{root}/{id}"));
        }
    }

    #[test]
    fn rotate_90_round_trip(
        w in 1i32..=24,
        h in 1i32..=24,
        seed in any::<u32>(),
    ) {
        let mut img = Rgb::filled(w, h, 0);
        for y in 0..h {
            for x in 0..w {
                let v = seed.wrapping_add((y * w + x) as u32);
                img.set(x, y, rgb((v & 0xff) as i32, ((v >> 8) & 0xff) as i32, ((v >> 16) & 0xff) as i32));
            }
        }
        let ccw = rotate_ccw_90(&img);
        prop_assert_eq!((ccw.width, ccw.height), (h, w));
        let back = rotate_cw_90(&ccw);
        prop_assert_eq!(back, img);
    }

    #[test]
    fn rgba_opaque_round_trip(
        w in 1i32..=16,
        h in 1i32..=16,
        r in any::<u8>(),
        g in any::<u8>(),
        b in any::<u8>(),
    ) {
        let img = Rgb::filled(w, h, rgb(i32::from(r), i32::from(g), i32::from(b)));
        let rgba = rgb_to_rgba(&img);
        let back = rgba_over_white(w, h, &rgba);
        prop_assert_eq!(back, img);
    }

    #[test]
    fn shrink_respects_max_side(
        w in 1i32..=80,
        h in 1i32..=80,
        max_side in 1i32..=60,
    ) {
        let img = Rgb::filled(w, h, rgb(100, 150, 200));
        let out = shrink_rgb(&img, max_side);
        prop_assert!(!out.is_null());
        prop_assert!(out.width.max(out.height) <= max_side);
    }

    #[test]
    fn local_file_url_round_trips_unix_paths(
        segments in prop::collection::vec("[a-zA-Z0-9ąćęłńóśźż_-][a-zA-Z0-9 ąćęłńóśźż._-]{0,11}", 1..=4),
    ) {
        let path = format!("/{}", segments.join("/"));
        let url = local_file_url(&path);
        prop_assert!(url.starts_with("file:///"));
        prop_assert_eq!(local_path(&url), path);
    }

    #[test]
    fn set_corner_always_stays_in_unit_square(
        idx in 0i32..=3,
        x in -5.0f64..5.0,
        y in -5.0f64..5.0,
    ) {
        let host = Rc::new(FakeScanHost::new());
        let flat = "/tmp/flat.jpg";
        host.seed_image(flat, &Rgb::filled(200, 150, rgb(120, 120, 120)));
        let mut s = ScanSession::new(host);
        prop_assert!(s.start("Notatka.md"));
        prop_assert!(s.open_photo(flat));
        s.set_corner(idx, x, y);
        let c = s.corner(idx);
        prop_assert!((0.0..=1.0).contains(&c.x));
        prop_assert!((0.0..=1.0).contains(&c.y));
    }
}
