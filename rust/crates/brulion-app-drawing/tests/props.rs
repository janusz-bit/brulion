mod common;

use brulion_app_drawing::canvas::{MAX_ZOOM, MIN_ZOOM, MouseButton};
use brulion_app_drawing::preview::{
    MAX_PREVIEW_SIDE, drawing_preview_url, fitted_preview_size, parse_drawing_provider_id,
    provider_id_from_url, safe_absolute_path,
};
use brulion_app_drawing::render::{Affine2D, dark_straight_rgba};
use brulion_drawing::geom::{Point, Size};
use brulion_drawing::palette::{Rgba, dark_rgba};
use proptest::prelude::*;

use common::{make_canvas, mouse_stroke};

#[derive(Debug, Clone)]
enum EditAction {
    Background(usize),
    Theme(usize),
    Paper(usize),
    Stroke(u16, u16, u16, u16),
    Rect(u16, u16, u16, u16),
}

const BACKGROUNDS: [&str; 3] = ["plain", "lines", "grid"];
const THEMES: [&str; 3] = ["auto", "light", "dark"];
const PAPERS: [&str; 4] = ["#ffffff", "#fff9db", "#dbe4ff", "#1a2a4a"];

fn edit_action() -> impl Strategy<Value = EditAction> {
    prop_oneof![
        (0..BACKGROUNDS.len()).prop_map(EditAction::Background),
        (0..THEMES.len()).prop_map(EditAction::Theme),
        (0..PAPERS.len()).prop_map(EditAction::Paper),
        (40u16..300, 40u16..300, 320u16..700, 320u16..520)
            .prop_map(|(x0, y0, x1, y1)| EditAction::Stroke(x0, y0, x1, y1)),
        (40u16..300, 40u16..300, 320u16..700, 320u16..520)
            .prop_map(|(x0, y0, x1, y1)| EditAction::Rect(x0, y0, x1, y1)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn viewport_scene_item_roundtrip(
        zoom in MIN_ZOOM..=MAX_ZOOM,
        cx in -50_000.0_f64..50_000.0,
        cy in -50_000.0_f64..50_000.0,
        px in -2_000.0_f64..2_000.0,
        py in -2_000.0_f64..2_000.0,
    ) {
        let (mut canvas, _) = make_canvas();
        canvas.set_zoom(zoom);
        canvas.set_center_x(cx);
        canvas.set_center_y(cy);
        let item = Point::new(px, py);
        let back = canvas.to_item(canvas.to_scene(item));
        prop_assert!((back.x - item.x).abs() < 1e-6);
        prop_assert!((back.y - item.y).abs() < 1e-6);
    }

    #[test]
    fn affine2d_inverse_roundtrips(
        tx in -1_000.0_f64..1_000.0,
        ty in -1_000.0_f64..1_000.0,
        sx in 0.1_f64..10.0,
        sy in 0.1_f64..10.0,
        angle in -std::f64::consts::PI..std::f64::consts::PI,
        px in -500.0_f64..500.0,
        py in -500.0_f64..500.0,
    ) {
        let mut t = Affine2D::identity();
        t.translate(tx, ty);
        t.rotate_radians(angle);
        t.scale(sx, sy);
        let inv = t.inverted().expect("invertible");
        let p = Point::new(px, py);
        let back = inv.map_point(t.map_point(p));
        prop_assert!((back.x - p.x).abs() < 1e-6);
        prop_assert!((back.y - p.y).abs() < 1e-6);
    }

    #[test]
    fn dark_straight_rgba_matches_palette_dark_rgba(
        rgba in prop::collection::vec(any::<u8>(), 4..=64)
            .prop_map(|mut v| { v.truncate(v.len() - (v.len() % 4)); v })
    ) {
        let got = dark_straight_rgba(&rgba);
        prop_assert_eq!(got.len(), rgba.len());
        for (src, dst) in rgba.as_chunks::<4>().0.iter().zip(got.as_chunks::<4>().0.iter()) {
            let expected = dark_rgba(Rgba::new(
                i32::from(src[0]),
                i32::from(src[1]),
                i32::from(src[2]),
                i32::from(src[3]),
            ));
            prop_assert_eq!(dst[0], expected.r as u8);
            prop_assert_eq!(dst[1], expected.g as u8);
            prop_assert_eq!(dst[2], expected.b as u8);
            prop_assert_eq!(dst[3], src[3]);
        }
    }

    #[test]
    fn fitted_preview_size_stays_in_bounds(
        nw in 1.0_f64..10_000.0,
        nh in 1.0_f64..10_000.0,
        rw in 0i32..20_000,
        rh in 0i32..20_000,
    ) {
        let (w, h) = fitted_preview_size(Size::new(nw, nh), rw, rh).unwrap();
        prop_assert!((1..=MAX_PREVIEW_SIDE).contains(&w));
        prop_assert!((1..=MAX_PREVIEW_SIDE).contains(&h));
        if rw > 0 {
            prop_assert!(w <= rw.min(MAX_PREVIEW_SIDE) + 1);
        }
        if rh > 0 {
            prop_assert!(h <= rh.min(MAX_PREVIEW_SIDE) + 1);
        }
    }

    #[test]
    fn preview_url_roundtrips_and_rejects_traversal(
        stem in "[a-zA-Z0-9 _ąćęłńóśźż#%()]{1,24}",
        ext in prop::sample::select(vec![".svg", ".excalidraw", ".md"]),
        dark in any::<bool>(),
    ) {
        let path = format!("/vault/{stem}{ext}");
        let url = drawing_preview_url(&path, "42-99", dark);
        let id = provider_id_from_url(&url, "drawing").unwrap();
        let parsed = parse_drawing_provider_id(id).unwrap();
        prop_assert_eq!(parsed.path, path);
        prop_assert_eq!(parsed.dark, dark);

        let traversal = format!("/vault/../{stem}{ext}");
        let nul_path = format!("/vault/{stem}\0{ext}");
        prop_assert!(!safe_absolute_path(&traversal));
        prop_assert!(!safe_absolute_path(&nul_path));
    }

    #[test]
    fn canvas_undo_redo_roundtrips_edit_sequences(
        actions in prop::collection::vec(edit_action(), 1..12)
    ) {
        let (mut canvas, _) = make_canvas();
        for action in actions {
            match action {
                EditAction::Background(i) => canvas.set_background(BACKGROUNDS[i]),
                EditAction::Theme(i) => canvas.set_theme(THEMES[i]),
                EditAction::Paper(i) => canvas.set_paper(PAPERS[i]),
                EditAction::Stroke(x0, y0, x1, y1) => {
                    canvas.set_tool("pen");
                    mouse_stroke(
                        &mut canvas,
                        Point::new(f64::from(x0), f64::from(y0)),
                        Point::new(f64::from(x1), f64::from(y1)),
                        4,
                        MouseButton::Left,
                    );
                }
                EditAction::Rect(x0, y0, x1, y1) => {
                    canvas.set_tool("rectangle");
                    mouse_stroke(
                        &mut canvas,
                        Point::new(f64::from(x0), f64::from(y0)),
                        Point::new(f64::from(x1), f64::from(y1)),
                        4,
                        MouseButton::Left,
                    );
                }
            }
        }
        let end_strokes = canvas.stroke_count();
        let end_bg = canvas.background().to_owned();
        let end_theme = canvas.theme().to_owned();
        let end_paper = canvas.paper().to_owned();

        let mut steps = 0usize;
        while canvas.can_undo() {
            canvas.undo();
            steps += 1;
        }
        prop_assert_eq!(canvas.stroke_count(), 0);
        prop_assert_eq!(canvas.background(), "plain");
        prop_assert_eq!(canvas.theme(), "auto");
        prop_assert_eq!(canvas.paper(), "#ffffff");

        for _ in 0..steps {
            canvas.redo();
        }
        prop_assert_eq!(canvas.stroke_count(), end_strokes);
        prop_assert_eq!(canvas.background(), end_bg.as_str());
        prop_assert_eq!(canvas.theme(), end_theme.as_str());
        prop_assert_eq!(canvas.paper(), end_paper.as_str());
    }
}
