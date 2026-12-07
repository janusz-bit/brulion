mod common;

use std::collections::HashSet;

use brulion_app_drawing::canvas::{
    CanvasEvent, DrawingCanvas, LoadStatus, Modifiers, MouseButton, MouseButtons, TabletEvent,
    TabletEventKind, TabletPointerType, TouchEvent, TouchPoint, TouchPointState,
};
use brulion_app_drawing::render::Color;
use brulion_drawing::drawingfile::{FileFormat, read_drawing_file};
use brulion_drawing::edit::{EditStamp, move_elements};
use brulion_drawing::excalidraw::looks_like_excalidraw_svg;
use brulion_drawing::excalidrawmd::{read_excalidraw_markdown, write_excalidraw_markdown};
use brulion_drawing::geom::{Point, Rect, Size};
use brulion_drawing::model::{
    COORDINATE_LIMIT, Drawing, Element, ElementType, PaperTheme, StrokePoint, bounds, editable,
    paper_theme_from_name, read_drawing,
};
use brulion_drawing::svgwrite::{SvgOptions, to_svg};
use brulion_qtjson::object_eq;
use brulion_util::pixels::encoded_png;

use common::{
    app_state_of, element_by_id, fixture, ink_file, make_canvas, mouse_click, mouse_event,
    mouse_stroke, shapes_file, solid_pixels, stroke_ids, strokes_file, stylus_stroke,
};

#[test]
fn background_is_an_undo_step_and_svg_roundtrips() {
    let (mut canvas, _) = make_canvas();
    canvas.set_background("lines");
    assert_eq!(canvas.background(), "lines");
    assert!(canvas.modified());
    canvas.set_background("grid");
    canvas.undo();
    assert_eq!(canvas.background(), "lines");
    canvas.undo();
    assert_eq!(canvas.background(), "plain");
    canvas.set_background("nonsense");
    assert!(canvas.can_redo());
    let bg_events = canvas
        .take_events()
        .into_iter()
        .filter(|e| *e == CanvasEvent::BackgroundChanged)
        .count();
    assert_eq!(bg_events, 4);

    // Draw with mouse, stylus, highlighter and roundtrip SVG cleanly.
    canvas.set_background("grid");
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 100.0),
        Point::new(300.0, 180.0),
        20,
        MouseButton::Left,
    );
    stylus_stroke(
        &mut canvas,
        Point::new(120.0, 260.0),
        Point::new(420.0, 230.0),
        25,
        0.2,
        0.8,
        TabletPointerType::Pen,
        MouseButtons::left(),
    );
    canvas.set_tool("highlighter");
    canvas.set_color(Color::rgb(0xff, 0xd4, 0x3b));
    canvas.set_pen_width(5.0);
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 140.0),
        Point::new(320.0, 140.0),
        10,
        MouseButton::Left,
    );
    let svg = canvas.svg();
    assert!(svg.starts_with(b"<svg "));
    let mut other = DrawingCanvas::default();
    assert_eq!(other.load(&svg), LoadStatus::Ok);
    assert_eq!(other.stroke_count(), 3);
    assert_eq!(other.background(), "grid");
    assert_eq!(other.svg(), svg);
    assert!(!other.modified());
}

#[test]
fn load_statuses_and_view_placement() {
    let cases: [(&str, Vec<u8>, LoadStatus, usize); 9] = [
        ("new", Vec::new(), LoadStatus::Ok, 0),
        (
            "excalidraw freehand",
            fixture("excalidraw_freedraw.svg"),
            LoadStatus::Ok,
            2,
        ),
        (
            "excalidraw with shapes",
            fixture("excalidraw_mixed.svg"),
            LoadStatus::Ok,
            3,
        ),
        (
            ".excalidraw",
            fixture("excalidraw_mixed.excalidraw"),
            LoadStatus::Ok,
            3,
        ),
        (
            "every kind of shape",
            fixture("excalidraw_shapes.svg"),
            LoadStatus::Ok,
            16,
        ),
        (
            "a frame",
            fixture("excalidraw_frame.svg"),
            LoadStatus::ReadOnly,
            0,
        ),
        (
            "plain svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec(),
            LoadStatus::NotDrawing,
            0,
        ),
        (
            "photo",
            b"\xff\xd8\xff\xe0 zdj\xc4\x99cie".to_vec(),
            LoadStatus::NotDrawing,
            0,
        ),
        (
            "broken payload",
            b"<svg><!-- payload-type:application/vnd.excalidraw+json --><!-- payload-start -->@@@<!-- payload-end --></svg>".to_vec(),
            LoadStatus::Corrupt,
            0,
        ),
    ];

    for (label, bytes, expected_status, expected_strokes) in cases {
        let (mut canvas, _) = make_canvas();
        mouse_stroke(
            &mut canvas,
            Point::new(10.0, 10.0),
            Point::new(50.0, 50.0),
            3,
            MouseButton::Left,
        );
        canvas.take_events();
        assert_eq!(canvas.load(&bytes), expected_status, "{label}");
        assert_eq!(
            canvas
                .take_events()
                .iter()
                .filter(|e| **e == CanvasEvent::LoadedChanged)
                .count(),
            1,
            "{label}"
        );
        assert_eq!(
            canvas.editable(),
            expected_status == LoadStatus::Ok,
            "{label}"
        );
        assert_eq!(canvas.stroke_count(), expected_strokes, "{label}");
        assert!(!canvas.modified(), "{label}");
        assert!(!canvas.can_undo(), "{label}");
        if expected_status != LoadStatus::Ok {
            assert!(canvas.svg().is_empty(), "{label}");
            mouse_stroke(
                &mut canvas,
                Point::new(100.0, 100.0),
                Point::new(200.0, 200.0),
                5,
                MouseButton::Left,
            );
            assert_eq!(canvas.stroke_count(), 0, "{label}");
        }
    }

    // load places the view from top-left at zoom 1, or zooms out to width on narrow view.
    let (mut canvas, _) = make_canvas();
    assert_eq!(
        canvas.load(&fixture("excalidraw_freedraw.svg")),
        LoadStatus::Ok
    );
    assert_eq!(canvas.zoom(), 1.0);
    let b = canvas.content_bounds();
    let tl = canvas.to_item(b.top_left());
    assert!((tl.x - 24.0).abs() < 0.5 && (tl.y - 24.0).abs() < 0.5);

    canvas.set_size(Size::new(120.0, 90.0));
    assert_eq!(
        canvas.load(&fixture("excalidraw_freedraw.svg")),
        LoadStatus::Ok
    );
    assert!(canvas.zoom() < 1.0);
    let a = canvas.to_item(b.top_left());
    let z = canvas.to_item(b.bottom_right());
    assert!((a.x - 24.0).abs() < 0.5 && (a.y - 24.0).abs() < 0.5);
    assert!((z.x - 96.0).abs() < 0.5);

    canvas.fit_all();
    let a = canvas.to_item(b.top_left());
    let z = canvas.to_item(b.bottom_right());
    assert!(a.x >= 23.5 && z.x <= 96.5 && (a.y - 24.0).abs() < 0.5 && z.y <= 66.5);
    assert!(((a.x + z.x) / 2.0 - 60.0).abs() < 0.5);
}

#[test]
fn external_changes_merge_and_during_gestures() {
    let (mut canvas, _) = make_canvas();
    assert_eq!(canvas.load(&strokes_file(&["a"], "plain")), LoadStatus::Ok);
    assert!(canvas.take_external(&strokes_file(&["a", "c"], "plain")));
    assert_eq!(canvas.stroke_count(), 2);
    assert!(!canvas.modified());

    canvas.set_tool("eraser");
    mouse_stroke(
        &mut canvas,
        Point::new(200.0, 30.0),
        Point::new(200.0, 70.0),
        4,
        MouseButton::Left,
    );
    canvas.set_tool("pen");
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 500.0),
        Point::new(300.0, 500.0),
        6,
        MouseButton::Left,
    );
    assert_eq!(canvas.stroke_count(), 2);
    assert!(canvas.modified());
    assert!(canvas.take_external(&strokes_file(&["a", "c", "d"], "plain")));
    let ids = stroke_ids(&canvas);
    assert_eq!(ids.len(), 3);
    assert_eq!(&ids[0..2], &["c", "d"]);
    assert_eq!(ids[2].len(), 21);
    assert!(canvas.modified());
    assert!(!canvas.can_undo());
    // Half-written file ignored.
    assert!(!canvas.take_external(b"<svg"));
    assert_eq!(canvas.stroke_count(), 3);

    // External change during an active stroke (pen, finger, mouse).
    for &(input, modified_before) in &[
        ("pen", false),
        ("pen", true),
        ("finger", false),
        ("mouse", false),
    ] {
        let (mut canvas, _) = make_canvas();
        canvas.set_finger_draws(true);
        assert_eq!(canvas.load(&strokes_file(&["a"], "plain")), LoadStatus::Ok);
        if modified_before {
            mouse_stroke(
                &mut canvas,
                Point::new(100.0, 560.0),
                Point::new(300.0, 560.0),
                6,
                MouseButton::Left,
            );
        }
        assert_eq!(canvas.modified(), modified_before);
        let at = |i: i32| Point::new(100.0 + 12.0 * f64::from(i), 400.0);
        let mut ts = 100u64;
        let mut send = |c: &mut DrawingCanvas, i: i32, phase: u8| {
            let p = at(i);
            ts += 8;
            match input {
                "pen" => {
                    c.handle_tablet(&TabletEvent {
                        kind: match phase {
                            0 => TabletEventKind::Press,
                            1 => TabletEventKind::Move,
                            _ => TabletEventKind::Release,
                        },
                        item_pos: p,
                        global_pos: p,
                        timestamp_ms: ts,
                        pointer_type: TabletPointerType::Pen,
                        buttons: if phase == 2 {
                            MouseButtons::none()
                        } else {
                            MouseButtons::left()
                        },
                        pressure: 0.3 + 0.01 * f64::from(i),
                        modifiers: Modifiers::default(),
                        on_top: true,
                        inside_item: true,
                    });
                }
                "finger" => {
                    c.touch(&TouchEvent {
                        cancelled: false,
                        points: vec![TouchPoint {
                            id: 1,
                            state: match phase {
                                0 => TouchPointState::Pressed,
                                1 => TouchPointState::Updated,
                                _ => TouchPointState::Released,
                            },
                            item_pos: p,
                        }],
                        modifiers: Modifiers::default(),
                    });
                }
                _ => match phase {
                    0 => {
                        c.mouse_press(&mouse_event(p, MouseButton::Left, MouseButtons::left()));
                    }
                    1 => {
                        c.mouse_move(&mouse_event(p, MouseButton::None, MouseButtons::left()));
                    }
                    _ => {
                        c.mouse_release(&mouse_event(p, MouseButton::Left, MouseButtons::none()));
                    }
                },
            }
        };
        send(&mut canvas, 0, 0);
        for i in 1..=10 {
            send(&mut canvas, i, 1);
        }
        assert!(canvas.busy());
        assert!(canvas.take_external(&strokes_file(&["a", "c"], "plain")));
        assert!(canvas.busy());
        for i in 11..=25 {
            send(&mut canvas, i, 1);
        }
        send(&mut canvas, 25, 2);
        assert!(!canvas.busy());
        let ids = stroke_ids(&canvas);
        assert_eq!(ids.len(), if modified_before { 4 } else { 3 });
        assert_eq!(&ids[0..2], &["a", "c"]);
        let s = canvas.current_drawing().strokes.last().unwrap();
        let first = canvas.to_scene(at(0)).x;
        let last = canvas.to_scene(at(25)).x;
        assert!(
            (s.points[0].x - first).abs() < 1.0 && (s.points.last().unwrap().x - last).abs() < 1.0
        );
        assert!(canvas.modified());
        assert!(canvas.can_undo());
    }

    // External change during erasing keeps already-erased strokes gone.
    let (mut canvas, _) = make_canvas();
    assert_eq!(
        canvas.load(&strokes_file(&["a", "c"], "plain")),
        LoadStatus::Ok
    );
    canvas.set_tool("eraser");
    canvas.mouse_press(&mouse_event(
        Point::new(200.0, 30.0),
        MouseButton::Left,
        MouseButtons::left(),
    ));
    canvas.mouse_move(&mouse_event(
        Point::new(200.0, 70.0),
        MouseButton::None,
        MouseButtons::left(),
    ));
    assert!(canvas.busy());
    assert!(canvas.take_external(&strokes_file(&["a", "c", "d"], "plain")));
    canvas.mouse_move(&mouse_event(
        Point::new(200.0, 90.0),
        MouseButton::None,
        MouseButtons::left(),
    ));
    canvas.mouse_release(&mouse_event(
        Point::new(200.0, 90.0),
        MouseButton::Left,
        MouseButtons::none(),
    ));
    assert_eq!(stroke_ids(&canvas), vec!["c", "d"]);
    assert!(canvas.modified());
}

#[test]
fn external_paper_background_and_theme_merges() {
    // Background merge.
    for &(here, saved_here, theirs, expected) in &[
        ("", false, "grid", "grid"),
        ("lines", false, "grid", "lines"),
        ("lines", true, "grid", "grid"),
        ("plain", false, "grid", "grid"),
    ] {
        let (mut canvas, _) = make_canvas();
        assert_eq!(canvas.load(&strokes_file(&["a"], "plain")), LoadStatus::Ok);
        if here == "plain" {
            canvas.set_background("lines");
            canvas.set_background("plain");
        } else if !here.is_empty() {
            canvas.set_background(here);
        }
        if saved_here {
            let svg = canvas.svg();
            canvas.mark_saved(&svg);
        }
        mouse_stroke(
            &mut canvas,
            Point::new(100.0, 500.0),
            Point::new(300.0, 500.0),
            6,
            MouseButton::Left,
        );
        assert!(canvas.modified());
        assert!(canvas.take_external(&strokes_file(&["a", "ż"], theirs)));
        assert_eq!(canvas.background(), expected);
        assert_eq!(canvas.stroke_count(), 3);
    }

    // Paper merge.
    let (mut canvas, _) = make_canvas();
    assert_eq!(canvas.load(&strokes_file(&["a"], "plain")), LoadStatus::Ok);
    canvas.set_paper("#fff9db");
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 500.0),
        Point::new(300.0, 500.0),
        6,
        MouseButton::Left,
    );
    let mut other = read_drawing(&strokes_file(&["a", "ż"], "plain")).unwrap();
    other.paper = "#dbe4ff".to_owned();
    assert!(canvas.take_external(&to_svg(&other, &SvgOptions::default())));
    assert_eq!(canvas.paper(), "#fff9db");
    assert_eq!(canvas.paper_color().hex_rgb(), "#fff9db");

    let svg = canvas.svg();
    canvas.mark_saved(&svg);
    assert!(canvas.take_external(&to_svg(&other, &SvgOptions::default())));
    assert_eq!(canvas.paper(), "#dbe4ff");
    assert_eq!(canvas.paper_color().hex_rgb(), "#dbe4ff");

    // Theme merge.
    for &(here, saved_here, theirs, expected) in &[
        ("", false, "dark", "dark"),
        ("light", false, "dark", "light"),
        ("light", true, "dark", "dark"),
        ("auto", false, "dark", "dark"),
        ("dark", true, "auto", "auto"),
    ] {
        let (mut canvas, _) = make_canvas();
        assert_eq!(canvas.load(&strokes_file(&["a"], "plain")), LoadStatus::Ok);
        if here == "auto" {
            canvas.set_theme("dark");
            canvas.set_theme("auto");
        } else if !here.is_empty() {
            canvas.set_theme(here);
        }
        if saved_here {
            let svg = canvas.svg();
            canvas.mark_saved(&svg);
        }
        mouse_stroke(
            &mut canvas,
            Point::new(100.0, 500.0),
            Point::new(300.0, 500.0),
            6,
            MouseButton::Left,
        );
        let mut other = read_drawing(&strokes_file(&["a", "ż"], "plain")).unwrap();
        other.theme = paper_theme_from_name(theirs);
        assert!(canvas.take_external(&to_svg(&other, &SvgOptions::default())));
        assert_eq!(canvas.theme(), expected);
        assert_eq!(canvas.stroke_count(), 3);
        let svg = canvas.svg();
        canvas.mark_saved(&svg);
        other.theme = PaperTheme::Light;
        assert!(canvas.take_external(&to_svg(&other, &SvgOptions::default())));
        assert_eq!(canvas.theme(), "light");
    }
}

#[test]
fn far_away_strokes_refused_and_view_clamped() {
    let (mut canvas, _) = make_canvas();
    let scene = br#"{"type":"excalidraw","version":2,"elements":[{"type":"freedraw","id":"daleko","x":1e18,"y":1e18,"points":[[0,0],[1024,1024]]}],"appState":{"brulionBackground":"lines"}}"#;
    assert_eq!(canvas.load(scene), LoadStatus::ReadOnly);
    assert_eq!(canvas.load(&[]), LoadStatus::Ok);
    canvas.set_background("grid");
    canvas.set_center_y(1e18);
    canvas.set_center_x(-1e18);
    assert_eq!(canvas.center_y(), COORDINATE_LIMIT);
    assert_eq!(canvas.center_x(), -COORDINATE_LIMIT);
    let plan = canvas.render_cache_plan(1.0);
    assert!(plan.paper.horizontal_lines.len() < 10_001);
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 100.0),
        Point::new(700.0, 100.0),
        10,
        MouseButton::Left,
    );
    assert_eq!(canvas.stroke_count(), 1);
    let mut again = DrawingCanvas::default();
    assert_eq!(again.load(&canvas.svg()), LoadStatus::Ok);
}

#[test]
fn themes_custom_paper_see_through_paper_and_swatches() {
    // Dark rendering matrix.
    for &(theme, app_dark, expected_dark) in &[
        ("auto", false, false),
        ("auto", true, true),
        ("light", true, false),
        ("dark", false, true),
        ("dark", true, true),
    ] {
        let (mut canvas, _) = make_canvas();
        canvas.set_app_dark(app_dark);
        canvas.set_background("lines");
        canvas.set_theme(theme);
        assert_eq!(canvas.theme(), theme);
        assert_eq!(canvas.dark(), expected_dark);
        assert_eq!(
            canvas.paper_color().hex_rgb(),
            if expected_dark { "#121212" } else { "#ffffff" }
        );
    }

    // Custom paper: undo/redo, invalid ignored, saved in SVG.
    for &(theme, app_dark, shown, is_dark) in &[
        ("light", false, "#fff9db", false),
        ("auto", true, "#1e1900", true),
        ("dark", false, "#1e1900", true),
    ] {
        let (mut canvas, _) = make_canvas();
        canvas.set_app_dark(app_dark);
        canvas.set_theme(theme);
        canvas.take_events();
        canvas.set_paper("#FFF9DB");
        assert_eq!(canvas.paper(), "#fff9db");
        assert!(canvas.modified());
        assert_eq!(canvas.paper_color().hex_rgb(), shown);
        assert_eq!(canvas.paper_is_dark(), is_dark);
        assert_eq!(
            app_state_of(&canvas.svg())
                .value("viewBackgroundColor")
                .to_qstring(),
            "#fff9db"
        );
        canvas.take_events();
        // Same color, malformed, or transparent ignored.
        for bad in ["#fff9db", "zielony", "#12345", "#fff9db80", ""] {
            canvas.set_paper(bad);
        }
        assert!(canvas.take_events().is_empty());
        canvas.undo();
        assert_eq!(canvas.paper(), "#ffffff");
        canvas.redo();
        assert_eq!(canvas.paper(), "#fff9db");
        let saved = canvas.svg();
        assert_eq!(canvas.load(&saved), LoadStatus::Ok);
        assert_eq!(canvas.paper(), "#fff9db");
        assert_eq!(canvas.paper_color().hex_rgb(), shown);
    }

    // Read-only refuses custom paper & theme.
    let (mut canvas, _) = make_canvas();
    assert_eq!(
        canvas.load(&fixture("excalidraw_frame.svg")),
        LoadStatus::ReadOnly
    );
    let before_paper = canvas.paper().to_owned();
    canvas.set_paper("#fff9db");
    canvas.set_theme("dark");
    assert_eq!(canvas.paper(), before_paper);
    assert_eq!(canvas.theme(), "auto");
    assert!(!canvas.modified());

    // Dark custom paper in light theme: ink contrast & paper_is_dark.
    let (mut canvas, _) = make_canvas();
    canvas.set_theme("light");
    assert!(canvas.ink_contrast("#ffffff") > 15.0);
    assert!(canvas.ink_contrast("#1a2a4a") < 3.0);
    canvas.set_paper("#1a2a4a");
    assert!(!canvas.dark());
    assert!(canvas.paper_is_dark());
    canvas.set_theme("dark");
    assert!(canvas.ink_contrast("#1a2a4a") < 3.0);
    assert!(canvas.ink_contrast("#ffffff") > 8.0);

    // See-through paper from Excalidraw resolves opaque over white.
    for &(paper, app_dark, shown) in &[
        ("#ffffff80", false, "#ffffff"),
        ("#ffffff80", true, "#121212"),
        ("#00000000", true, "#121212"),
        ("#1f243080", false, "#8f9197"),
    ] {
        let (mut canvas, _) = make_canvas();
        let d = Drawing {
            paper: paper.to_owned(),
            ..Drawing::default()
        };
        canvas.set_app_dark(app_dark);
        assert_eq!(
            canvas.load(&to_svg(&d, &SvgOptions::default())),
            LoadStatus::Ok
        );
        assert_eq!(
            canvas.paper_color().hex_argb(),
            format!("#ff{}", &shown[1..])
        );
    }

    // Theme is an undo step and saved; appDark is no edit.
    let (mut canvas, _) = make_canvas();
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 100.0),
        Point::new(300.0, 100.0),
        10,
        MouseButton::Left,
    );
    let svg = canvas.svg();
    canvas.mark_saved(&svg);
    canvas.take_events();
    canvas.set_app_dark(true);
    assert!(canvas.dark());
    assert!(!canvas.modified());
    let ev = canvas.take_events();
    assert!(ev.contains(&CanvasEvent::RenderChanged));
    assert!(!ev.contains(&CanvasEvent::ContentChanged));

    canvas.set_theme("light");
    canvas.take_events();
    canvas.set_app_dark(false);
    canvas.set_app_dark(true);
    assert!(!canvas.take_events().contains(&CanvasEvent::RenderChanged));

    canvas.set_theme("dark");
    assert_eq!(canvas.theme(), "dark");
    assert!(canvas.modified());
    let dark_svg = canvas.svg();
    assert_eq!(
        app_state_of(&dark_svg).value("brulionTheme").to_qstring(),
        "dark"
    );
    assert!(
        dark_svg
            .windows(b"fill=\"#121212\"".len())
            .any(|w| w == b"fill=\"#121212\"")
    );
    canvas.undo();
    assert_eq!(canvas.theme(), "light");
    canvas.set_theme("sepia");
    assert_eq!(canvas.theme(), "auto");

    // Live stroke snapshot updates dark color immediately.
    let (mut canvas, _) = make_canvas();
    canvas.set_app_dark(true);
    canvas.mouse_press(&mouse_event(
        Point::new(100.0, 400.0),
        MouseButton::Left,
        MouseButtons::left(),
    ));
    canvas.mouse_move(&mouse_event(
        Point::new(300.0, 400.0),
        MouseButton::None,
        MouseButtons::left(),
    ));
    assert!(canvas.busy());
    let snap_dark = canvas.prepare_snapshot(1.0);
    assert_eq!(snap_dark.live_color.hex_rgb(), "#caced8");
    canvas.set_app_dark(false);
    let snap_light = canvas.prepare_snapshot(1.0);
    assert_eq!(snap_light.live_color.hex_rgb(), "#1f2430");
    canvas.mouse_release(&mouse_event(
        Point::new(300.0, 400.0),
        MouseButton::Left,
        MouseButtons::none(),
    ));

    // Display colors of swatches and 48 paper colors.
    let (mut canvas, _) = make_canvas();
    let ink = Color::rgb(0x1f, 0x24, 0x30);
    assert_eq!(canvas.display_color(ink, false), ink);
    canvas.set_app_dark(true);
    assert_eq!(canvas.display_color(ink, false).hex_rgb(), "#caced8");
    assert_eq!(
        canvas
            .display_color(Color::rgb(0xf0, 0x8c, 0x00), false)
            .hex_rgb(),
        "#b86200"
    );
    assert_eq!(
        canvas
            .display_color(Color::rgb(0xff, 0xd4, 0x3b), true)
            .hex_rgb(),
        "#ffd43b"
    );
    assert_eq!(canvas.display_color_name("#1f2430", false), "#caced8");
    assert_eq!(canvas.display_color_name("#ffd43b", true), "#ffd43b");
    assert_eq!(canvas.display_color_name("#801f2430", true), "#801f2430");
    assert_eq!(canvas.display_color_name("nie kolor", false), "");

    let colors = canvas.paper_colors();
    assert_eq!(colors.len(), 48);
    assert_eq!(colors[0], "#ffffff");
    assert_eq!(colors[11], "#000000");
    assert_eq!(colors[12], Color::from_hsl_f(0.0, 0.9, 0.93, 1.0).hex_rgb());
    assert_eq!(
        colors[12 + 12 + 4],
        Color::from_hsl_f((4.0_f64 / 12.0) as f32, 0.75, 0.82, 1.0).hex_rgb()
    );
    assert_eq!(
        colors[47],
        Color::from_hsl_f((11.0_f64 / 12.0) as f32, 0.5, 0.25, 1.0).hex_rgb()
    );
    assert!(
        colors
            .iter()
            .all(|c| c.len() == 7 && Color::from_css_hex(c).is_some())
    );
    assert!(canvas.has_bytes(b"x"));
    assert!(!canvas.has_bytes(b""));
    assert_eq!(canvas.load_empty(), LoadStatus::Ok);
    assert_eq!(canvas.load(&ink_file(PaperTheme::Dark)), LoadStatus::Ok);
    assert_eq!(canvas.theme(), "dark");
}

#[test]
fn excalidraw_shapes_json_and_obsidian_markdown_roundtrips() {
    // Excalidraw SVG with shapes & Polish text.
    let (mut canvas, _) = make_canvas();
    let bytes = fixture("excalidraw_mixed.svg");
    assert_eq!(canvas.load(&bytes), LoadStatus::Ok);
    assert!(canvas.editable());
    assert_eq!(
        stroke_ids(&canvas),
        vec![
            "Qk8_3vL1nYbXc0Rr2mT9a",
            "rect_00000000000000001",
            "text_00000000000000001",
        ]
    );
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 100.0),
        Point::new(300.0, 160.0),
        10,
        MouseButton::Left,
    );
    let written = read_drawing(&canvas.svg()).unwrap();
    assert!(editable(&written));
    assert_eq!(written.strokes.len(), 4);
    assert_eq!(written.strokes[1].r#type, ElementType::Rectangle);
    assert_eq!(written.strokes[2].text, "Zażółć gęślą jaźń");
    let orig = read_drawing(&bytes).unwrap();
    assert!(object_eq(
        &written.strokes[1].element,
        &orig.strokes[1].element
    ));

    // .excalidraw JSON scene.
    let (mut canvas, _) = make_canvas();
    assert_eq!(
        canvas.load(&fixture("excalidraw_freedraw.excalidraw")),
        LoadStatus::Ok
    );
    assert_eq!(canvas.format(), "excalidraw");
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 400.0),
        Point::new(300.0, 460.0),
        10,
        MouseButton::Left,
    );
    let json_bytes = canvas.file_bytes();
    assert!(json_bytes.starts_with(b"{\n  \""));
    assert!(json_bytes.ends_with(b"}\n"));
    let back = read_drawing_file(&json_bytes).unwrap();
    assert_eq!(back.format, FileFormat::Excalidraw);
    assert_eq!(back.drawing.strokes.len(), 3);
    assert_eq!(canvas.load(&[]), LoadStatus::Ok);
    assert_eq!(canvas.format(), "svg");
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 400.0),
        Point::new(300.0, 460.0),
        10,
        MouseButton::Left,
    );
    assert!(looks_like_excalidraw_svg(&canvas.file_bytes()));

    // Obsidian Excalidraw Markdown: load, save, tombstones, merge, text markdown preservation.
    let (mut canvas, _) = make_canvas();
    let md_bytes = fixture("obsidian_freedraw.excalidraw.md");
    assert_eq!(canvas.load(&md_bytes), LoadStatus::Ok);
    assert_eq!(canvas.format(), "excalidrawMd");
    assert!(!canvas.legacy());
    assert!(canvas.is_known_file(&md_bytes));
    assert_eq!(canvas.stroke_count(), 2);
    let layout = read_excalidraw_markdown(&md_bytes).unwrap();
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 400.0),
        Point::new(300.0, 460.0),
        10,
        MouseButton::Left,
    );
    let written = canvas.file_bytes();
    assert_eq!(
        &written[..layout.layout.scene_from],
        &md_bytes[..layout.layout.scene_from]
    );
    assert!(written.ends_with(b"\n```\n%%"));
    let back = read_drawing_file(&written).unwrap();
    assert_eq!(back.format, FileFormat::ExcalidrawMarkdown);
    assert_eq!(back.drawing.strokes.len(), 3);
    let drawn_id = back.drawing.strokes.last().unwrap().id.clone();
    assert!(looks_like_excalidraw_svg(&canvas.svg()));
    canvas.mark_saved(&written);
    assert!(canvas.is_known_file(&written));
    assert!(!canvas.modified());

    // Erase the newly drawn stroke -> recorded as tombstone.
    canvas.set_tool("eraser");
    mouse_stroke(
        &mut canvas,
        Point::new(200.0, 380.0),
        Point::new(200.0, 480.0),
        6,
        MouseButton::Left,
    );
    assert_eq!(canvas.stroke_count(), 2);
    let erased = read_excalidraw_markdown(&canvas.file_bytes()).unwrap();
    let buried: Vec<String> = erased
        .layout
        .tombstones
        .iter()
        .filter_map(|v| v.as_object().map(|o| o.value("id").to_qstring()))
        .collect();
    assert_eq!(buried, vec!["deleted_stroke_0000001".to_owned(), drawn_id]);

    // External merge of Obsidian Markdown keeps remote back-of-card note.
    let (mut canvas, _) = make_canvas();
    assert_eq!(canvas.load(&md_bytes), LoadStatus::Ok);
    let read = read_excalidraw_markdown(&md_bytes).unwrap();
    let mut other = read.drawing;
    other.strokes.push(Element {
        id: "zObsidianu".to_owned(),
        points: vec![
            StrokePoint {
                x: 500.0,
                y: 100.0,
                pressure: 0.5,
            },
            StrokePoint {
                x: 600.0,
                y: 140.0,
                pressure: 0.5,
            },
        ],
        ..Element::default()
    });
    let theirs = String::from_utf8(write_excalidraw_markdown(
        &read.layout,
        &other,
        1_761_600_000_000,
    ))
    .unwrap()
    .replace(
        "Notatka z tyłu: Zażółć gęślą jaźń",
        "Notatka z tyłu: dopisana w Obsidianie",
    )
    .into_bytes();
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 400.0),
        Point::new(300.0, 460.0),
        10,
        MouseButton::Left,
    );
    assert!(canvas.take_external(&theirs));
    assert_eq!(canvas.stroke_count(), 4);
    let merged_bytes = canvas.file_bytes();
    assert!(
        String::from_utf8_lossy(&merged_bytes).contains("Notatka z tyłu: dopisana w Obsidianie")
    );
    assert!(!canvas.take_external(&fixture("obsidian_legacy.excalidraw.md")));
    assert_eq!(canvas.stroke_count(), 4);

    // Read-only / legacy Obsidian Markdown.
    for &(name, status, legacy, fmt) in &[
        (
            "obsidian_legacy.excalidraw.md",
            LoadStatus::ReadOnly,
            true,
            "excalidrawMd",
        ),
        (
            "obsidian_frame.excalidraw.md",
            LoadStatus::ReadOnly,
            false,
            "excalidrawMd",
        ),
    ] {
        let (mut canvas, _) = make_canvas();
        assert_eq!(canvas.load(&fixture(name)), status);
        assert!(!canvas.editable());
        assert_eq!(canvas.legacy(), legacy);
        assert_eq!(canvas.format(), fmt);
        assert!(canvas.file_bytes().is_empty());
    }
    let (mut canvas, _) = make_canvas();
    assert_eq!(
        canvas.load("---\ntytul: Notatka\n---\n# Notatka\n\nTekst ąę.\n".as_bytes()),
        LoadStatus::NotDrawing
    );
    assert_eq!(canvas.format(), "");

    // Embedded pictures in Obsidian Markdown are shown in-memory, never written back.
    let (mut canvas, _) = make_canvas();
    let mixed = fixture("obsidian_mixed.excalidraw.md");
    assert_eq!(canvas.load(&mixed), LoadStatus::Ok);
    assert_eq!(canvas.embedded_files().len(), 1);
    assert_eq!(canvas.embedded_files()[0].file_id, "a1b2c3d4e5f60718");
    assert_eq!(
        canvas.embedded_files()[0].link,
        "Pasted Image 20261028143205.png"
    );
    let png = encoded_png(&solid_pixels(8, 8, Color::rgb(255, 0, 0)));
    assert!(!canvas.provide_embedded_file("nie ma", &png));
    assert!(!canvas.provide_embedded_file("a1b2c3d4e5f60718", b"to nie obraz"));
    assert!(canvas.provide_embedded_file("a1b2c3d4e5f60718", &png));
    assert!(
        canvas
            .current_drawing()
            .files
            .contains_key("a1b2c3d4e5f60718")
    );
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 400.0),
        Point::new(300.0, 460.0),
        10,
        MouseButton::Left,
    );
    let written = canvas.file_bytes();
    let back = read_drawing_file(&written).unwrap();
    assert!(!back.drawing.files.contains_key("a1b2c3d4e5f60718"));
    assert!(canvas.take_external(&mixed));
    assert!(
        canvas
            .current_drawing()
            .files
            .contains_key("a1b2c3d4e5f60718")
    );
    assert_eq!(canvas.load(&shapes_file()), LoadStatus::Ok);
    assert!(canvas.embedded_files().is_empty());

    // Text entries keep their Markdown wikilink when nudged, and update when text is edited.
    let (mut canvas, _) = make_canvas();
    let linked = String::from_utf8(mixed)
        .unwrap()
        .replace(
            "\nZażółć gęślą jaźń ^Zt8xQw1a\n",
            "\nZażółć [[gęślą]] jaźń ^Zt8xQw1a\n",
        )
        .into_bytes();
    let linked_read = read_excalidraw_markdown(&linked).unwrap();
    assert_eq!(canvas.load(&linked), LoadStatus::Ok);
    for _ in 0..2 {
        canvas.select_all();
        canvas.nudge_selection(10.0, 0.0);
        let written = canvas.file_bytes();
        assert_eq!(
            &written[..linked_read.layout.scene_from],
            &linked[..linked_read.layout.scene_from]
        );
        canvas.mark_saved(&written);
    }
    canvas.clear_selection();
    canvas.take_events();
    canvas.edit_text("Zt8xQw1a");
    let req = canvas.text_request().cloned().expect("text request");
    canvas.commit_text(&req, "Żółw");
    let written = canvas.file_bytes();
    assert!(String::from_utf8_lossy(&written).contains("\n## Text Elements\nŻółw ^Zt8xQw1a\n"));
}

#[test]
fn external_merge_shapes_undo_after_save_and_prepared_sync() {
    // External merge with shapes: independent moves merge cleanly.
    let (mut canvas, _) = make_canvas();
    let base = shapes_file();
    assert_eq!(canvas.load(&base), LoadStatus::Ok);
    canvas.set_tool("select");
    canvas.select(&["prostokat".to_owned()]);
    canvas.nudge_selection(50.0, 0.0);
    let mut theirs = read_drawing(&base).unwrap();
    let stamp = EditStamp {
        now: 1_761_600_000_000,
        ..EditStamp::default()
    };
    move_elements(
        &mut theirs,
        &HashSet::from(["elipsa".to_owned()]),
        Point::new(0.0, 50.0),
        &stamp,
    );
    assert!(canvas.take_external(&to_svg(&theirs, &SvgOptions::default())));
    assert_eq!(
        element_by_id(&canvas, "prostokat").unwrap().r#box,
        Rect::new(150.0, 100.0, 200.0, 100.0)
    );
    assert_eq!(
        element_by_id(&canvas, "elipsa").unwrap().r#box,
        Rect::new(400.0, 150.0, 100.0, 100.0)
    );
    assert_eq!(canvas.selection(), vec!["prostokat"]);

    // Undo after save stamps a higher version so subsequent external merges keep it.
    let (mut canvas, _) = make_canvas();
    assert_eq!(canvas.load(&shapes_file()), LoadStatus::Ok);
    canvas.set_tool("select");
    canvas.select(&["prostokat".to_owned()]);
    canvas.nudge_selection(50.0, 0.0);
    let saved = canvas.file_bytes();
    canvas.mark_saved(&saved);
    let saved_version = element_by_id(&canvas, "prostokat").unwrap().version;
    canvas.undo();
    assert!(element_by_id(&canvas, "prostokat").unwrap().version > saved_version);
    canvas.select(&["prostokat".to_owned()]);
    canvas.nudge_selection(0.0, 80.0);
    let mut theirs = read_drawing(&saved).unwrap();
    theirs.strokes.push(Element {
        id: "tam".to_owned(),
        points: vec![
            StrokePoint {
                x: 100.0,
                y: 450.0,
                pressure: 0.5,
            },
            StrokePoint {
                x: 300.0,
                y: 450.0,
                pressure: 0.5,
            },
        ],
        ..Element::default()
    });
    assert!(canvas.take_external(&to_svg(&theirs, &SvgOptions::default())));
    assert_eq!(
        element_by_id(&canvas, "prostokat").unwrap().r#box,
        Rect::new(100.0, 180.0, 200.0, 100.0)
    );
    assert!(element_by_id(&canvas, "tam").is_some());

    // Prepared follows duplicate ids and same-version/different-nonce external updates.
    let square = |id: &str, x: f64, version: i32, nonce: i32| Element {
        r#type: ElementType::Rectangle,
        id: id.to_owned(),
        r#box: Rect::new(x, x, 10.0, 10.0),
        version,
        version_nonce: nonce,
        ..Element::default()
    };
    let twins = Drawing {
        strokes: vec![
            square("bliźniak", 0.0, 1, 7),
            square("bliźniak", 500.0, 1, 7),
            square("c", 200.0, 1, 3),
        ],
        ..Drawing::default()
    };
    assert_eq!(
        canvas.load(&to_svg(&twins, &SvgOptions::default())),
        LoadStatus::Ok
    );
    assert_eq!(canvas.content_bounds(), bounds(canvas.current_drawing()));
    canvas.select(&["c".to_owned()]);
    canvas.nudge_selection(5.0, 0.0);
    assert!(canvas.content_bounds().contains(Point::new(5.0, 5.0)));
    assert!(canvas.content_bounds().contains(Point::new(505.0, 505.0)));

    let here = Drawing {
        strokes: vec![square("x", 0.0, 2, 11)],
        ..Drawing::default()
    };
    let there = Drawing {
        strokes: vec![square("x", 300.0, 2, 22)],
        ..Drawing::default()
    };
    assert_eq!(
        canvas.load(&to_svg(&here, &SvgOptions::default())),
        LoadStatus::Ok
    );
    assert!(canvas.take_external(&to_svg(&there, &SvgOptions::default())));
    assert_eq!(
        canvas.current_drawing().strokes[0].r#box.top_left(),
        Point::new(300.0, 300.0)
    );
    assert!(!canvas.content_bounds().contains(Point::new(5.0, 5.0)));
    canvas.set_zoom(1.0);
    canvas.set_center_x(400.0);
    canvas.set_center_y(300.0);
    canvas.set_tool("select");
    let hit_pt = canvas.to_item(Point::new(300.0, 305.0));
    mouse_click(&mut canvas, hit_pt);
    assert_eq!(canvas.selection(), vec!["x"]);

    // layer_elsewhere delegates cache rendering and exposes LayerState.
    canvas.take_events();
    canvas.set_layer_elsewhere(true);
    assert!(canvas.layer_elsewhere());
    let snap = canvas.prepare_snapshot(1.0);
    assert!(snap.layer_elsewhere);
    assert!(snap.cache_plan.is_none());
    let layer = canvas.layer();
    assert!(!layer.dark);
    assert!(layer.backdrop.is_none());
}
