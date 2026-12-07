mod common;

use std::f64::consts::{FRAC_PI_2, PI};

use brulion_app_drawing::canvas::{
    CanvasEvent, CursorShape, LoadStatus, MAX_PASTED_TEXT, Modifiers, MouseButton, MouseButtons,
    ROTATE_HANDLE_DISTANCE, StylePatch, TabletPointerType, TouchEvent, TouchPoint, TouchPointState,
};
use brulion_app_drawing::host::DrawingHost;
use brulion_app_drawing::render::Color;
use brulion_drawing::geom::{Point, Rect, Size};
use brulion_drawing::geometry::{element_bounds, points_rect};
use brulion_drawing::model::{
    Arrowhead, Drawing, Element, ElementType, FillStyle, StrokeStyle, TextAlign, VerticalAlign,
    is_linear, read_drawing,
};
use brulion_drawing::svgwrite::{SvgOptions, to_svg};

use common::{
    element_by_id, load_shapes_in_view, make_canvas, mouse_click, mouse_event, mouse_stroke,
    mouse_stroke_mod, select_rectangle, shapes_file, stroke_ids, stylus_path, stylus_stroke,
    touch_drag,
};

#[test]
fn shapes_with_mouse_stylus_and_finger() {
    let cases: [(&str, Point, bool, Option<ElementType>, Rect); 10] = [
        (
            "rectangle",
            Point::new(300.0, 200.0),
            false,
            Some(ElementType::Rectangle),
            Rect::new(100.0, 100.0, 200.0, 100.0),
        ),
        (
            "ellipse",
            Point::new(300.0, 200.0),
            false,
            Some(ElementType::Ellipse),
            Rect::new(100.0, 100.0, 200.0, 100.0),
        ),
        (
            "diamond",
            Point::new(300.0, 200.0),
            false,
            Some(ElementType::Diamond),
            Rect::new(100.0, 100.0, 200.0, 100.0),
        ),
        (
            "line",
            Point::new(300.0, 150.0),
            false,
            Some(ElementType::Line),
            Rect::new(100.0, 100.0, 200.0, 50.0),
        ),
        (
            "arrow",
            Point::new(300.0, 150.0),
            false,
            Some(ElementType::Arrow),
            Rect::new(100.0, 100.0, 200.0, 50.0),
        ),
        (
            "triangle",
            Point::new(300.0, 200.0),
            false,
            Some(ElementType::Line),
            Rect::new(100.0, 100.0, 200.0, 100.0),
        ),
        (
            "star",
            Point::new(300.0, 200.0),
            false,
            Some(ElementType::Line),
            Rect::new(100.0, 100.0, 200.0, 100.0),
        ),
        (
            "cloud",
            Point::new(300.0, 180.0),
            true,
            Some(ElementType::Line),
            Rect::new(100.0, 100.0, 200.0, 200.0),
        ),
        (
            "rectangle",
            Point::new(300.0, 180.0),
            true,
            Some(ElementType::Rectangle),
            Rect::new(100.0, 100.0, 200.0, 200.0),
        ),
        (
            "rectangle",
            Point::new(101.0, 101.0),
            false,
            None,
            Rect::default(),
        ),
    ];

    for (tool, to, shift, expected_type, expected_box) in cases {
        let (mut canvas, _) = make_canvas();
        canvas.set_tool(tool);
        assert_eq!(canvas.tool(), tool);
        canvas.set_color(Color::rgb(0x2f, 0x6f, 0xdd));
        canvas.set_pen_width(2.0);
        let mods = Modifiers {
            shift,
            ..Modifiers::default()
        };
        mouse_stroke_mod(
            &mut canvas,
            Point::new(100.0, 100.0),
            to,
            8,
            MouseButton::Left,
            mods,
        );
        assert!(!canvas.busy());
        let Some(kind) = expected_type else {
            assert_eq!(canvas.stroke_count(), 0);
            continue;
        };
        assert_eq!(canvas.stroke_count(), 1, "tool {tool}");
        let s = &canvas.current_drawing().strokes[0];
        assert_eq!(s.r#type, kind);
        assert_eq!(s.color, "#2f6fdd");
        assert_eq!(s.width, 4.0);
        assert_eq!(s.roughness, 0);
        if is_linear(s.r#type) {
            assert_eq!(points_rect(&s.points), expected_box);
        } else {
            assert_eq!(s.r#box, expected_box);
        }
        assert_eq!(canvas.tool(), tool);
        assert_eq!(canvas.selection_count(), 0);
        canvas.undo();
        assert_eq!(canvas.stroke_count(), 0);
        canvas.redo();
        assert_eq!(canvas.stroke_count(), 1);
    }

    // Stylus draws ellipse, eraser end erases it regardless of tool.
    let (mut canvas, _) = make_canvas();
    canvas.set_tool("ellipse");
    stylus_stroke(
        &mut canvas,
        Point::new(200.0, 200.0),
        Point::new(320.0, 260.0),
        10,
        0.3,
        0.8,
        TabletPointerType::Pen,
        MouseButtons::left(),
    );
    assert_eq!(canvas.stroke_count(), 1);
    assert_eq!(
        canvas.current_drawing().strokes[0].r#box,
        Rect::new(200.0, 200.0, 120.0, 60.0)
    );
    stylus_stroke(
        &mut canvas,
        Point::new(180.0, 230.0),
        Point::new(220.0, 230.0),
        4,
        0.5,
        0.5,
        TabletPointerType::Eraser,
        MouseButtons::left(),
    );
    assert_eq!(canvas.stroke_count(), 0);

    // Finger draws shape vs pans; second finger cancels shape into pinch.
    for finger_draws in [true, false] {
        let (mut canvas, _) = make_canvas();
        canvas.set_finger_draws(finger_draws);
        canvas.set_tool("rectangle");
        let c0 = canvas.center();
        touch_drag(
            &mut canvas,
            Point::new(200.0, 200.0),
            Point::new(300.0, 280.0),
            8,
        );
        assert_eq!(canvas.stroke_count(), usize::from(finger_draws));
        assert_eq!(canvas.center() != c0, !finger_draws);

        canvas.set_finger_draws(true);
        canvas.touch(&TouchEvent {
            cancelled: false,
            points: vec![TouchPoint {
                id: 1,
                state: TouchPointState::Pressed,
                item_pos: Point::new(200.0, 400.0),
            }],
            modifiers: Modifiers::default(),
        });
        canvas.touch(&TouchEvent {
            cancelled: false,
            points: vec![TouchPoint {
                id: 1,
                state: TouchPointState::Updated,
                item_pos: Point::new(260.0, 440.0),
            }],
            modifiers: Modifiers::default(),
        });
        assert!(canvas.busy());
        canvas.touch(&TouchEvent {
            cancelled: false,
            points: vec![
                TouchPoint {
                    id: 1,
                    state: TouchPointState::Stationary,
                    item_pos: Point::new(260.0, 440.0),
                },
                TouchPoint {
                    id: 2,
                    state: TouchPointState::Pressed,
                    item_pos: Point::new(400.0, 440.0),
                },
            ],
            modifiers: Modifiers::default(),
        });
        canvas.touch(&TouchEvent {
            cancelled: false,
            points: vec![
                TouchPoint {
                    id: 1,
                    state: TouchPointState::Released,
                    item_pos: Point::new(250.0, 440.0),
                },
                TouchPoint {
                    id: 2,
                    state: TouchPointState::Released,
                    item_pos: Point::new(420.0, 440.0),
                },
            ],
            modifiers: Modifiers::default(),
        });
        assert_eq!(canvas.stroke_count(), usize::from(finger_draws));
    }
}

#[test]
fn every_polygon_tool_draws_shows_overlay_and_roundtrips() {
    for tool in [
        "triangle",
        "rightTriangle",
        "parallelogram",
        "trapezoid",
        "pentagon",
        "hexagon",
        "star",
        "blockArrow",
        "callout",
        "heart",
        "cloud",
    ] {
        let (mut canvas, _) = make_canvas();
        canvas.set_tool(tool);
        assert_eq!(canvas.tool(), tool);
        canvas.mouse_press(&mouse_event(
            Point::new(100.0, 100.0),
            MouseButton::Left,
            MouseButtons::left(),
        ));
        canvas.mouse_move(&mouse_event(
            Point::new(200.0, 200.0),
            MouseButton::None,
            MouseButtons::left(),
        ));
        assert!(canvas.busy());
        let snap = canvas.prepare_snapshot(1.0);
        assert_eq!(snap.overlay_elements.len(), 1, "tool {tool}");
        canvas.mouse_release(&mouse_event(
            Point::new(300.0, 200.0),
            MouseButton::Left,
            MouseButtons::none(),
        ));
        assert_eq!(canvas.stroke_count(), 1);
        let e = &canvas.current_drawing().strokes[0];
        assert!(e.polygon, "tool {tool}");
        let read = read_drawing(&canvas.file_bytes()).unwrap();
        assert!(read.strokes[0].polygon);
        assert_eq!(read.strokes[0].points.len(), e.points.len());
        for (a, b) in read.strokes[0].points.iter().zip(&e.points) {
            assert!((a.x - b.x).abs() < 0.011 && (a.y - b.y).abs() < 0.011);
        }
    }
}

#[test]
fn handles_resize_rotate_scale_together_cancel_and_cursors() {
    // Resize handles (corners, edges, Shift proportional).
    let cases = [
        (
            Point::new(306.0, 206.0),
            Point::new(50.0, 20.0),
            false,
            Rect::new(100.0, 100.0, 250.0, 120.0),
        ),
        (
            Point::new(94.0, 94.0),
            Point::new(-20.0, -10.0),
            false,
            Rect::new(80.0, 90.0, 220.0, 110.0),
        ),
        (
            Point::new(306.0, 150.0),
            Point::new(40.0, 99.0),
            false,
            Rect::new(100.0, 100.0, 240.0, 100.0),
        ),
        (
            Point::new(200.0, 206.0),
            Point::new(99.0, 30.0),
            false,
            Rect::new(100.0, 100.0, 200.0, 130.0),
        ),
        (
            Point::new(306.0, 206.0),
            Point::new(100.0, 0.0),
            true,
            Rect::new(100.0, 100.0, 300.0, 150.0),
        ),
    ];

    for (handle, drag, shift, expected_box) in cases {
        let (mut canvas, _) = make_canvas();
        select_rectangle(&mut canvas);
        let from = canvas.to_item(handle);
        let to = from + drag;
        let mods = Modifiers {
            shift,
            ..Modifiers::default()
        };
        mouse_stroke_mod(&mut canvas, from, to, 4, MouseButton::Left, mods);
        assert!(!canvas.busy());
        let e = element_by_id(&canvas, "prostokat").unwrap();
        assert_eq!(e.r#box, expected_box);
        assert_eq!(e.width, 4.0);
        assert_eq!(canvas.selection_count(), 1);
        canvas.undo();
        assert_eq!(
            element_by_id(&canvas, "prostokat").unwrap().r#box,
            Rect::new(100.0, 100.0, 200.0, 100.0)
        );
        canvas.redo();
        assert_eq!(
            element_by_id(&canvas, "prostokat").unwrap().r#box,
            expected_box
        );
    }

    // Cancel resize via cancel_gesture leaves rectangle untouched.
    let (mut canvas, _) = make_canvas();
    select_rectangle(&mut canvas);
    let from = canvas.to_item(Point::new(306.0, 206.0));
    let to = canvas.to_item(Point::new(506.0, 306.0));
    canvas.mouse_press(&mouse_event(from, MouseButton::Left, MouseButtons::left()));
    canvas.mouse_move(&mouse_event(to, MouseButton::None, MouseButtons::left()));
    assert!(canvas.busy());
    let snap = canvas.prepare_snapshot(1.0);
    assert_eq!(snap.overlay_elements.len(), 1);
    assert!(canvas.cancel_gesture());
    assert!(!canvas.busy());
    canvas.mouse_release(&mouse_event(to, MouseButton::Left, MouseButtons::none()));
    assert_eq!(
        element_by_id(&canvas, "prostokat").unwrap().r#box,
        Rect::new(100.0, 100.0, 200.0, 100.0)
    );
    assert!(!canvas.can_undo());

    // Hover cursors over rotate handle, resize handle, inside frame, outside frame.
    let (mut canvas, _) = make_canvas();
    select_rectangle(&mut canvas);
    let rot = canvas.to_item(Point::new(200.0, 94.0 - ROTATE_HANDLE_DISTANCE));
    canvas.hover_move(rot);
    assert_eq!(canvas.cursor(), Some(CursorShape::PointingHand));
    let right = canvas.to_item(Point::new(306.0, 150.0));
    canvas.hover_move(right);
    assert_eq!(canvas.cursor(), Some(CursorShape::SizeHor));
    let inside = canvas.to_item(Point::new(200.0, 150.0));
    canvas.hover_move(inside);
    assert_eq!(canvas.cursor(), Some(CursorShape::SizeAll));
    canvas.hover_move(Point::new(10.0, 10.0));
    assert_eq!(canvas.cursor(), Some(CursorShape::Arrow));

    // Rotate handle: quarter turn, turned edge resize, inside move, and Shift 15-degree snap.
    let (mut canvas, _) = make_canvas();
    select_rectangle(&mut canvas);
    let from = canvas.to_item(Point::new(200.0, 94.0 - ROTATE_HANDLE_DISTANCE));
    let to = canvas.to_item(Point::new(272.0, 150.0));
    mouse_stroke(&mut canvas, from, to, 6, MouseButton::Left);
    let e = element_by_id(&canvas, "prostokat").unwrap();
    assert!((e.angle - FRAC_PI_2).abs() < 0.02);
    assert_eq!(e.r#box, Rect::new(100.0, 100.0, 200.0, 100.0));

    // Bottom edge handle is now at left (200 - 56, 150).
    let edge_from = canvas.to_item(Point::new(144.0, 150.0));
    let edge_to = canvas.to_item(Point::new(114.0, 150.0));
    mouse_stroke(&mut canvas, edge_from, edge_to, 6, MouseButton::Left);
    let e = element_by_id(&canvas, "prostokat").unwrap();
    assert!((e.r#box.height() - 130.0).abs() < 2.0);
    assert!((e.angle - FRAC_PI_2).abs() < 0.02);

    // Move inside rotated frame.
    let before_center = e.r#box.center();
    let m_from = canvas.to_item(Point::new(200.0, 150.0));
    let m_to = canvas.to_item(Point::new(210.0, 160.0));
    mouse_stroke(&mut canvas, m_from, m_to, 6, MouseButton::Left);
    assert_ne!(
        element_by_id(&canvas, "prostokat").unwrap().r#box.center(),
        before_center
    );

    // Shift snaps rotation to 15° steps.
    canvas.undo();
    canvas.undo();
    canvas.undo();
    canvas.select(&["prostokat".to_owned()]);
    let start = canvas.to_item(Point::new(200.0, 94.0 - ROTATE_HANDLE_DISTANCE));
    let end = canvas.to_item(Point::new(260.0, 100.0));
    mouse_stroke_mod(
        &mut canvas,
        start,
        end,
        4,
        MouseButton::Left,
        Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    );
    let degrees = element_by_id(&canvas, "prostokat").unwrap().angle * 180.0 / PI;
    assert!(((degrees / 15.0).round() * 15.0 - degrees).abs() < 1e-6);

    // Several elements scale together proportionally.
    let (mut canvas, _) = make_canvas();
    load_shapes_in_view(&mut canvas);
    canvas.set_tool("select");
    canvas.select(&["prostokat".to_owned(), "elipsa".to_owned()]);
    let corner = canvas.selection_outer_rect().bottom_right();
    mouse_stroke(
        &mut canvas,
        corner,
        corner + Point::new(100.0, 0.0),
        4,
        MouseButton::Left,
    );
    let r = element_by_id(&canvas, "prostokat").unwrap();
    let scale = r.r#box.width() / 200.0;
    assert!(scale > 1.1);
    assert!((r.r#box.height() / 100.0 - scale).abs() < 0.02);
    canvas.undo();
    assert_eq!(
        element_by_id(&canvas, "prostokat").unwrap().r#box,
        Rect::new(100.0, 100.0, 200.0, 100.0)
    );
    assert_eq!(
        element_by_id(&canvas, "tlo").unwrap().r#box,
        Rect::new(40.0, 500.0, 60.0, 60.0)
    );

    // Wide reach for finger & stylus handles.
    let (mut canvas, _) = make_canvas();
    select_rectangle(&mut canvas);
    canvas.set_finger_draws(true);
    let corner = canvas.to_item(Point::new(306.0, 206.0));
    touch_drag(
        &mut canvas,
        corner + Point::new(10.0, 6.0),
        corner + Point::new(60.0, 56.0),
        6,
    );
    assert_eq!(
        element_by_id(&canvas, "prostokat").unwrap().r#box.size(),
        Size::new(250.0, 150.0)
    );
    let right = canvas.to_item(Point::new(356.0, 175.0));
    stylus_stroke(
        &mut canvas,
        right,
        right + Point::new(44.0, 0.0),
        6,
        0.5,
        0.5,
        TabletPointerType::Pen,
        MouseButtons::left(),
    );
    assert_eq!(
        element_by_id(&canvas, "prostokat").unwrap().r#box.width(),
        294.0
    );

    // Small element moves when pressed inside instead of grabbing handles.
    let (mut canvas, _) = make_canvas();
    assert_eq!(canvas.load(&shapes_file()), LoadStatus::Ok);
    canvas.set_tool("rectangle");
    mouse_stroke(
        &mut canvas,
        Point::new(600.0, 400.0),
        Point::new(610.0, 410.0),
        4,
        MouseButton::Left,
    );
    canvas.set_tool("select");
    let before = canvas.current_drawing().strokes.last().unwrap().clone();
    canvas.select(std::slice::from_ref(&before.id));
    mouse_stroke(
        &mut canvas,
        Point::new(605.0, 405.0),
        Point::new(655.0, 405.0),
        4,
        MouseButton::Left,
    );
    let after = canvas.current_drawing().strokes.last().unwrap();
    assert_eq!(after.r#box.size(), before.r#box.size());
    assert_eq!(after.r#box.left(), before.r#box.left() + 50.0);

    // Rotate handle moves below frame when no room above; selectionOuterRect contains all handles.
    let (mut canvas, _) = make_canvas();
    assert_eq!(canvas.load(&shapes_file()), LoadStatus::Ok);
    canvas.set_tool("select");
    let shift = canvas.to_item(Point::new(0.0, 100.0)).y - 10.0;
    let cy = canvas.center_y();
    canvas.set_center_y(cy + shift);
    canvas.select(&["prostokat".to_owned()]);
    let below = canvas.to_item(Point::new(200.0, 206.0 + ROTATE_HANDLE_DISTANCE));
    let dest = canvas.to_item(Point::new(284.0, 150.0));
    mouse_stroke(&mut canvas, below, dest, 6, MouseButton::Left);
    assert!(
        (element_by_id(&canvas, "prostokat").unwrap().angle - (2.0 * PI - FRAC_PI_2)).abs() < 0.02
    );

    let (mut canvas, _) = make_canvas();
    select_rectangle(&mut canvas);
    let outer = canvas.selection_outer_rect();
    assert!(outer.contains(canvas.to_item(Point::new(200.0, 94.0 - ROTATE_HANDLE_DISTANCE))));
    assert!(outer.contains(canvas.to_item(Point::new(306.0, 206.0))));
    canvas.clear_selection();
    assert!(canvas.selection_outer_rect().is_empty());
    canvas.select(&["prostokat".to_owned()]);
    canvas.edit_text("napis");
    assert!(canvas.text_editing());
    let corner = canvas.to_item(Point::new(306.0, 206.0));
    canvas.mouse_press(&mouse_event(
        corner,
        MouseButton::Left,
        MouseButtons::left(),
    ));
    assert!(!canvas.busy());
    canvas.mouse_release(&mouse_event(
        corner,
        MouseButton::Left,
        MouseButtons::none(),
    ));
}

#[test]
fn box_lasso_selection_styles_actions_align_and_distribute() {
    // Box selection mode.
    let (mut canvas, _) = make_canvas();
    load_shapes_in_view(&mut canvas);
    canvas.set_tool("select");
    canvas.take_events();
    canvas.set_select_mode("box");
    assert_eq!(canvas.select_mode(), "box");
    assert!(
        canvas
            .take_events()
            .contains(&CanvasEvent::SelectModeChanged)
    );
    let p1 = canvas.to_item(Point::new(60.0, 60.0));
    let p2 = canvas.to_item(Point::new(540.0, 240.0));
    mouse_stroke(&mut canvas, p1, p2, 6, MouseButton::Left);
    assert_eq!(canvas.selection(), vec!["prostokat", "elipsa"]);
    canvas.clear_selection();
    let p3 = canvas.to_item(Point::new(150.0, 240.0));
    mouse_stroke(&mut canvas, p1, p3, 6, MouseButton::Left);
    assert_eq!(canvas.selection_count(), 0);
    let tap = canvas.to_item(Point::new(100.0, 150.0));
    mouse_click(&mut canvas, tap);
    assert_eq!(canvas.selection(), vec!["prostokat"]);
    canvas.set_select_mode("koło");
    assert_eq!(canvas.select_mode(), "lasso");

    // Lasso selects freehand strokes and moves them with zoom scaling.
    let (mut canvas, _) = make_canvas();
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 100.0),
        Point::new(300.0, 100.0),
        10,
        MouseButton::Left,
    );
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 200.0),
        Point::new(300.0, 200.0),
        10,
        MouseButton::Left,
    );
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 450.0),
        Point::new(300.0, 450.0),
        10,
        MouseButton::Left,
    );
    let before = canvas.current_drawing().clone();
    canvas.set_zoom(1.0);
    canvas.set_tool("select");
    stylus_path(
        &mut canvas,
        &[
            Point::new(60.0, 60.0),
            Point::new(360.0, 60.0),
            Point::new(360.0, 260.0),
            Point::new(60.0, 260.0),
            Point::new(60.0, 70.0),
        ],
    );
    assert_eq!(canvas.selection_count(), 2);
    assert_eq!(
        canvas.selection(),
        vec![before.strokes[0].id.clone(), before.strokes[1].id.clone()]
    );
    assert!(canvas.selection_rect().contains(Point::new(200.0, 150.0)));
    mouse_stroke(
        &mut canvas,
        Point::new(200.0, 150.0),
        Point::new(260.0, 190.0),
        6,
        MouseButton::Left,
    );
    for i in 0..2 {
        assert_eq!(
            canvas.current_drawing().strokes[i].points[0].x,
            before.strokes[i].points[0].x + 60.0
        );
        assert_eq!(
            canvas.current_drawing().strokes[i].points[0].y,
            before.strokes[i].points[0].y + 40.0
        );
    }
    canvas.undo();
    assert_eq!(
        canvas.current_drawing().strokes[0].points,
        before.strokes[0].points
    );
    canvas.redo();
    canvas.set_zoom(2.0);
    let inside = canvas.selection_rect().center();
    let x0 = canvas.current_drawing().strokes[0].points[0].x;
    mouse_stroke(
        &mut canvas,
        inside,
        inside + Point::new(40.0, 0.0),
        4,
        MouseButton::Left,
    );
    assert_eq!(canvas.current_drawing().strokes[0].points[0].x, x0 + 20.0);

    // Selection style, rotate, flip, group/ungroup.
    let (mut canvas, _) = make_canvas();
    select_rectangle(&mut canvas);
    let st = canvas.selection_style();
    assert!(st.fillable);
    assert_eq!(st.fill.as_deref(), Some("transparent"));
    assert_eq!(st.thickness, Some(2));
    assert_eq!(st.stroke_style, Some(StrokeStyle::Solid));
    assert_eq!(st.opacity, Some(100));
    assert!(!st.text);
    assert!(!st.heads);
    assert!(!st.can_group);

    canvas.style_selection(&StylePatch {
        fill: Some("#a5d8ff".to_owned()),
        ..StylePatch::default()
    });
    assert_eq!(canvas.selection_style().fill.as_deref(), Some("#a5d8ff"));
    canvas.style_selection(&StylePatch {
        fill_style: Some("cross-hatch".to_owned()),
        stroke_style: Some("dotted".to_owned()),
        opacity: Some(50),
        thickness: Some(0),
        rounded: Some(true),
        ..StylePatch::default()
    });
    let e = element_by_id(&canvas, "prostokat").unwrap();
    assert_eq!(e.fill_style, FillStyle::CrossHatch);
    assert_eq!(e.stroke_style, StrokeStyle::Dotted);
    assert_eq!(e.opacity, 50);
    assert_eq!(e.width, 1.0);
    assert_eq!(e.roundness, 3);
    canvas.undo();
    assert_eq!(element_by_id(&canvas, "prostokat").unwrap().opacity, 100);

    // Invalid patch changes nothing.
    canvas.style_selection(&StylePatch {
        fill: Some("nie kolor".to_owned()),
        fill_style: Some("?".to_owned()),
        font_size: Some(-3.0),
        ..StylePatch::default()
    });
    assert_eq!(element_by_id(&canvas, "prostokat").unwrap().fill, "#a5d8ff");

    // Rotate & flip actions.
    canvas.rotate_selection(90.0);
    assert!((element_by_id(&canvas, "prostokat").unwrap().angle - FRAC_PI_2).abs() < 1e-6);
    canvas.flip_selection("horizontal");
    assert!((element_by_id(&canvas, "prostokat").unwrap().angle - 3.0 * FRAC_PI_2).abs() < 1e-6);
    canvas.undo();
    canvas.undo();

    // Group and ungroup.
    canvas.select(&["prostokat".to_owned(), "elipsa".to_owned()]);
    assert!(canvas.selection_style().can_group);
    canvas.group_selection();
    assert!(!canvas.selection_style().can_group);
    assert!(canvas.selection_style().can_ungroup);
    canvas.clear_selection();
    let p_rect = canvas.to_item(Point::new(100.0, 150.0));
    mouse_click(&mut canvas, p_rect);
    assert_eq!(canvas.selection_count(), 2);
    canvas.ungroup_selection();
    canvas.clear_selection();
    let p_right = canvas.to_item(Point::new(300.0, 150.0));
    mouse_click(&mut canvas, p_right);
    assert_eq!(canvas.selection(), vec!["prostokat"]);

    // Text font size styling and arrowheads on arrow.
    canvas.select(&["napis".to_owned()]);
    assert_eq!(canvas.selection_style().font_size, Some(36.0));
    assert!(!canvas.selection_style().thick);
    canvas.style_selection(&StylePatch {
        font_size: Some(16.0),
        ..StylePatch::default()
    });
    let read = read_drawing(&canvas.file_bytes()).unwrap();
    let napis = read.strokes.iter().find(|s| s.id == "napis").unwrap();
    assert_eq!(napis.font_size, 16.0);

    canvas.set_tool("arrow");
    mouse_stroke(
        &mut canvas,
        Point::new(50.0, 50.0),
        Point::new(180.0, 50.0),
        4,
        MouseButton::Left,
    );
    let arrow_id = canvas.current_drawing().strokes.last().unwrap().id.clone();
    canvas.set_tool("select");
    canvas.select(&[arrow_id.clone()]);
    assert!(canvas.selection_style().heads);
    canvas.style_selection(&StylePatch {
        start_head: Some("triangle".to_owned()),
        end_head: Some("diamond".to_owned()),
        ..StylePatch::default()
    });
    let arrow = element_by_id(&canvas, &arrow_id).unwrap();
    assert_eq!(arrow.start_arrowhead, Arrowhead::Triangle);
    assert_eq!(arrow.end_arrowhead, Arrowhead::Diamond);

    // Selection actions: delete, duplicate, recolor, front, back, nudge.
    for action in ["delete", "duplicate", "recolour", "front", "back", "nudge"] {
        let (mut canvas, _) = make_canvas();
        assert_eq!(canvas.load(&shapes_file()), LoadStatus::Ok);
        canvas.set_tool("select");
        canvas.select_all();
        assert_eq!(canvas.selection(), vec!["prostokat", "elipsa", "napis"]);
        canvas.select(&["prostokat".to_owned()]);
        let before = stroke_ids(&canvas);
        match action {
            "delete" => {
                canvas.delete_selection();
                assert_eq!(stroke_ids(&canvas), vec!["tlo", "elipsa", "napis"]);
                assert_eq!(canvas.selection_count(), 0);
            }
            "duplicate" => {
                canvas.duplicate_selection();
                assert_eq!(canvas.stroke_count(), 5);
                let copy = canvas.selection();
                assert_eq!(copy.len(), 1);
                assert_ne!(copy[0], "prostokat");
                assert_eq!(
                    element_by_id(&canvas, &copy[0]).unwrap().r#box,
                    Rect::new(110.0, 110.0, 200.0, 100.0)
                );
                assert_eq!(
                    stroke_ids(&canvas).iter().position(|id| id == &copy[0]),
                    Some(2)
                );
            }
            "recolour" => {
                canvas.recolor_selection(Color::rgb(0x2f, 0x9e, 0x44));
                assert_eq!(
                    element_by_id(&canvas, "prostokat").unwrap().color,
                    "#2f9e44"
                );
                assert_eq!(element_by_id(&canvas, "elipsa").unwrap().color, "#1f2430");
            }
            "front" => {
                canvas.reorder_selection("front");
                assert_eq!(
                    stroke_ids(&canvas),
                    vec!["tlo", "elipsa", "napis", "prostokat"]
                );
            }
            "back" => {
                canvas.reorder_selection("front");
                canvas.reorder_selection("back");
                assert_eq!(
                    stroke_ids(&canvas),
                    vec!["tlo", "prostokat", "elipsa", "napis"]
                );
            }
            _ => {
                canvas.nudge_selection(1.0, 0.0);
                canvas.nudge_selection(0.0, 10.0);
                assert_eq!(
                    element_by_id(&canvas, "prostokat").unwrap().r#box,
                    Rect::new(101.0, 110.0, 200.0, 100.0)
                );
            }
        }
        canvas.undo();
        if action == "nudge" || action == "back" {
            canvas.undo();
        }
        assert_eq!(stroke_ids(&canvas), before);
        assert!(!canvas.cancel_gesture());
        canvas.set_tool("pen");
        assert_eq!(canvas.selection_count(), 0);
    }

    // Align and distribute.
    let (mut canvas, _) = make_canvas();
    assert_eq!(canvas.load(&shapes_file()), LoadStatus::Ok);
    canvas.set_tool("select");
    canvas.select(&["prostokat".to_owned()]);
    assert!(!canvas.selection_style().can_align);
    canvas.align_selection("left");
    assert!(!canvas.can_undo());

    canvas.select_all();
    assert!(canvas.selection_style().can_align);
    assert!(canvas.selection_style().can_distribute);
    canvas.align_selection("top");
    let top = element_bounds(element_by_id(&canvas, "prostokat").unwrap()).top();
    assert_eq!(
        element_bounds(element_by_id(&canvas, "napis").unwrap()).top(),
        top
    );
    assert_eq!(
        element_bounds(element_by_id(&canvas, "elipsa").unwrap()).top(),
        top
    );
    assert_eq!(
        element_by_id(&canvas, "tlo").unwrap().r#box,
        Rect::new(40.0, 500.0, 60.0, 60.0)
    );
    canvas.distribute_selection("horizontal");
    canvas.align_selection("nowhere");
    canvas.distribute_selection("diagonal");
    assert_eq!(canvas.selection_count(), 3);
    canvas.undo();
    canvas.undo();
    assert_eq!(
        element_by_id(&canvas, "napis").unwrap().r#box.top_left(),
        Point::new(100.0, 300.0)
    );
    assert!(!canvas.can_undo());
}

#[test]
fn text_labels_polygon_labels_unchanged_and_locked_shapes() {
    let (mut canvas, host) = make_canvas();
    canvas.set_tool("text");
    canvas.set_font_size(28.0);
    canvas.set_color(Color::rgb(0x70, 0x48, 0xe8));
    canvas.take_events();
    mouse_click(&mut canvas, Point::new(200.0, 200.0));
    assert!(canvas.text_editing());
    let req = canvas.text_request().cloned().expect("text request");
    assert!(req.id.is_empty());
    assert_eq!(req.font_size, 28.0);
    assert_eq!(req.align_name(), "left");

    // Clicking while text is editing requests commit.
    canvas.take_events();
    mouse_click(&mut canvas, Point::new(500.0, 500.0));
    assert!(
        canvas
            .take_events()
            .contains(&CanvasEvent::TextCommitRequested)
    );

    canvas.commit_text(&req, "Zażółć gęślą jaźń 🙂");
    assert!(!canvas.text_editing());
    assert_eq!(canvas.stroke_count(), 1);
    let t = canvas.current_drawing().strokes[0].clone();
    assert_eq!(t.r#type, ElementType::Text);
    assert_eq!(t.text, "Zażółć gęślą jaźń 🙂");
    assert_eq!(t.color, "#7048e8");
    assert_eq!(t.font_size, 28.0);
    assert!(t.r#box.width() > 100.0);
    assert!((t.r#box.height() - 28.0 * 1.15).abs() < 0.01);
    assert!((t.r#box.top() + t.r#box.height() / 2.0 - 200.0).abs() < 0.01);

    // Double-click with select tool edits text.
    canvas.set_tool("select");
    let at = canvas.to_item(t.r#box.center());
    host.advance_monotonic_ms(100);
    mouse_click(&mut canvas, at);
    host.advance_monotonic_ms(50);
    mouse_click(&mut canvas, at);
    assert!(canvas.text_editing());
    let req2 = canvas.text_request().cloned().unwrap();
    assert_eq!(req2.id, t.id);
    assert_eq!(req2.text, "Zażółć gęślą jaźń 🙂");
    canvas.commit_text(&req2, "Ćma");
    assert_eq!(canvas.current_drawing().strokes[0].text, "Ćma");
    assert!(canvas.current_drawing().strokes[0].r#box.width() < t.r#box.width());

    // Emptied deletes text; undo restores; cancel changes nothing.
    canvas.edit_text(&t.id);
    let req3 = canvas.text_request().cloned().unwrap();
    canvas.commit_text(&req3, "");
    assert_eq!(canvas.stroke_count(), 0);
    canvas.undo();
    assert_eq!(canvas.current_drawing().strokes[0].text, "Ćma");
    canvas.edit_text(&t.id);
    canvas.cancel_text();
    assert!(!canvas.text_editing());
    assert_eq!(canvas.stroke_count(), 1);

    // Shape label via text tool tap inside rectangle.
    canvas.set_tool("rectangle");
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 400.0),
        Point::new(300.0, 500.0),
        6,
        MouseButton::Left,
    );
    let rect_id = canvas.current_drawing().strokes.last().unwrap().id.clone();
    canvas.set_tool("text");
    mouse_click(&mut canvas, Point::new(150.0, 470.0));
    let req_label = canvas.text_request().cloned().unwrap();
    assert_eq!(req_label.container_id, rect_id);
    assert_eq!(req_label.align_name(), "center");
    assert_eq!(req_label.valign_name(), "middle");
    canvas.commit_text(&req_label, "Etykieta");
    assert_eq!(canvas.stroke_count(), 3);
    let label = &canvas.current_drawing().strokes[2];
    assert_eq!(label.container_id, rect_id);
    assert_eq!(
        canvas.current_drawing().strokes[1].bound_ids,
        vec![label.id.clone()]
    );
    assert!((label.r#box.center().x - 200.0).abs() < 0.6);
    assert!((label.r#box.center().y - 450.0).abs() < 0.6);
    canvas.set_tool("select");
    canvas.select(&[rect_id]);
    assert_eq!(canvas.selection_count(), 2);
    canvas.delete_selection();
    assert_eq!(canvas.stroke_count(), 1);

    // Polygon label with text tool.
    let (mut canvas, _) = make_canvas();
    canvas.set_tool("triangle");
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 100.0),
        Point::new(300.0, 300.0),
        6,
        MouseButton::Left,
    );
    let tri_id = canvas.current_drawing().strokes[0].id.clone();
    canvas.set_tool("text");
    let inside_tri = canvas.to_item(Point::new(200.0, 250.0));
    mouse_click(&mut canvas, inside_tri);
    let req_tri = canvas.text_request().cloned().unwrap();
    assert_eq!(req_tri.container_id, tri_id);
    canvas.commit_text(&req_tri, "Trójkąt");
    assert_eq!(canvas.stroke_count(), 2);
    let back = read_drawing(&canvas.file_bytes()).unwrap();
    assert_eq!(back.strokes.last().unwrap().container_id, tri_id);
    canvas.set_tool("select");
    canvas.select(&[tri_id.clone()]);
    assert_eq!(canvas.selection_count(), 2);

    // Unchanged text is no edit (no undo step, no rewrap).
    let (mut canvas, _) = make_canvas();
    let t_el = Element {
        r#type: ElementType::Text,
        id: "napis".to_owned(),
        r#box: Rect::new(100.0, 100.0, 123.45, 25.0),
        text: "Zażółć gęślą".to_owned(),
        original_text: "Zażółć gęślą".to_owned(),
        font_family: 5,
        version: 3,
        ..Element::default()
    };
    let r_el = Element {
        r#type: ElementType::Rectangle,
        id: "ramka".to_owned(),
        r#box: Rect::new(100.0, 300.0, 80.0, 40.0),
        bound_ids: vec!["etykieta".to_owned()],
        ..Element::default()
    };
    let l_el = Element {
        r#type: ElementType::Text,
        id: "etykieta".to_owned(),
        container_id: "ramka".to_owned(),
        text: "Ala ma kota\ni psa".to_owned(),
        original_text: "Ala ma kota i psa".to_owned(),
        r#box: Rect::new(105.0, 302.0, 70.0, 36.0),
        text_align: TextAlign::Center,
        vertical_align: VerticalAlign::Middle,
        font_family: 5,
        version: 3,
        ..Element::default()
    };
    let d = Drawing {
        strokes: vec![t_el, r_el, l_el],
        ..Drawing::default()
    };
    assert_eq!(
        canvas.load(&to_svg(&d, &SvgOptions::default())),
        LoadStatus::Ok
    );
    let before = canvas.current_drawing().clone();
    for id in ["napis", "etykieta"] {
        canvas.edit_text(id);
        let req = canvas.text_request().cloned().unwrap();
        let text = req.text.clone();
        canvas.commit_text(&req, &text);
        assert!(!canvas.text_editing());
    }
    assert!(!canvas.modified());
    assert!(!canvas.can_undo());
    for (a, b) in canvas.current_drawing().strokes.iter().zip(&before.strokes) {
        assert_eq!(a.version, b.version);
        assert_eq!(a.r#box, b.r#box);
        assert_eq!(a.text, b.text);
    }
    canvas.edit_text("etykieta");
    let req_label = canvas.text_request().cloned().unwrap();
    assert_eq!(req_label.width, 70.0);
    assert_eq!(req_label.text, "Ala ma kota i psa");
    canvas.cancel_text();

    // Locked shape keeps its label against eraser, text tool, and double-click.
    let (mut canvas, host) = make_canvas();
    let locked_rect = Element {
        r#type: ElementType::Rectangle,
        id: "tlo".to_owned(),
        r#box: Rect::new(100.0, 100.0, 200.0, 100.0),
        locked: true,
        bound_ids: vec!["podpis".to_owned()],
        ..Element::default()
    };
    let locked_label = Element {
        r#type: ElementType::Text,
        id: "podpis".to_owned(),
        container_id: "tlo".to_owned(),
        r#box: Rect::new(170.0, 138.0, 60.0, 24.0),
        text: "Tło".to_owned(),
        original_text: "Tło".to_owned(),
        text_align: TextAlign::Center,
        vertical_align: VerticalAlign::Middle,
        ..Element::default()
    };
    let d = Drawing {
        strokes: vec![locked_rect, locked_label],
        ..Drawing::default()
    };
    assert_eq!(
        canvas.load(&to_svg(&d, &SvgOptions::default())),
        LoadStatus::Ok
    );
    canvas.set_zoom(1.0);
    canvas.set_center_x(400.0);
    canvas.set_center_y(300.0);
    canvas.set_tool("eraser");
    mouse_stroke(
        &mut canvas,
        Point::new(160.0, 150.0),
        Point::new(240.0, 150.0),
        6,
        MouseButton::Left,
    );
    assert_eq!(stroke_ids(&canvas), vec!["tlo", "podpis"]);
    assert!(!canvas.modified());
    canvas.set_tool("text");
    mouse_click(&mut canvas, Point::new(200.0, 150.0));
    let req = canvas.text_request().cloned().unwrap();
    assert!(req.id.is_empty());
    assert!(req.container_id.is_empty());
    canvas.cancel_text();
    canvas.set_tool("select");
    canvas.take_events();
    host.advance_monotonic_ms(100);
    mouse_click(&mut canvas, Point::new(200.0, 150.0));
    host.advance_monotonic_ms(50);
    mouse_click(&mut canvas, Point::new(200.0, 150.0));
    assert!(!canvas.text_editing());
    assert_eq!(canvas.selection_count(), 0);
}

#[test]
fn copy_cut_paste_eraser_on_shapes_and_ensure_visible() {
    let (mut canvas, host) = make_canvas();
    assert_eq!(canvas.load(&shapes_file()), LoadStatus::Ok);
    canvas.set_tool("select");
    assert!(!canvas.copy_selection());
    canvas.select(&["prostokat".to_owned(), "napis".to_owned()]);
    assert!(canvas.copy_selection());
    let clip_val = brulion_qtjson::parse(host.clipboard_text().as_bytes()).unwrap();
    let clip_obj = clip_val.as_object().unwrap();
    assert_eq!(clip_obj.value("type").to_qstring(), "excalidraw/clipboard");
    assert_eq!(clip_obj.value("elements").as_array().unwrap().len(), 2);

    let out = canvas.paste();
    assert_eq!(out.pasted, 2);
    assert_eq!(out.skipped, 0);
    assert!(!out.text);
    assert_eq!(canvas.stroke_count(), 6);
    let pasted = canvas.selection();
    assert_eq!(pasted.len(), 2);
    assert!(!pasted.contains(&"prostokat".to_owned()));
    assert!(!pasted.contains(&"napis".to_owned()));
    canvas.undo();
    assert_eq!(canvas.stroke_count(), 4);

    // Cut = copy + delete.
    canvas.select(&["elipsa".to_owned()]);
    assert!(canvas.cut_selection());
    assert_eq!(canvas.stroke_count(), 3);
    assert_eq!(canvas.paste().pasted, 1);
    assert_eq!(canvas.stroke_count(), 4);

    // Plain Polish text paste & limits & skipped Excalidraw frame.
    let res = canvas.paste_text("Zażółć gęślą jaźń\r\nDruga linia");
    assert!(res.text);
    assert_eq!(res.pasted, 1);
    assert_eq!(
        canvas.current_drawing().strokes.last().unwrap().text,
        "Zażółć gęślą jaźń\nDruga linia"
    );
    assert_eq!(canvas.paste_text("").pasted, 0);
    assert_eq!(canvas.paste_text("   ").pasted, 0);
    let huge = "x".repeat(MAX_PASTED_TEXT + 1);
    assert_eq!(canvas.paste_text(&huge).pasted, 0);

    let frame = r#"{"type":"excalidraw/clipboard","elements":[{"id":"f","type":"frame","x":0,"y":0,"width":10,"height":10}],"files":{}}"#;
    let res = canvas.paste_text(frame);
    assert_eq!(res.pasted, 0);
    assert_eq!(res.skipped, 1);

    // Eraser erases shapes/text but never locked elements.
    let (mut canvas, _) = make_canvas();
    assert_eq!(canvas.load(&shapes_file()), LoadStatus::Ok);
    canvas.set_zoom(1.0);
    canvas.set_center_x(400.0);
    canvas.set_center_y(300.0);
    canvas.set_tool("eraser");
    mouse_stroke(
        &mut canvas,
        Point::new(80.0, 150.0),
        Point::new(120.0, 150.0),
        4,
        MouseButton::Left,
    );
    mouse_stroke(
        &mut canvas,
        Point::new(440.0, 150.0),
        Point::new(460.0, 150.0),
        4,
        MouseButton::Left,
    );
    mouse_stroke(
        &mut canvas,
        Point::new(50.0, 520.0),
        Point::new(90.0, 540.0),
        4,
        MouseButton::Left,
    );
    assert_eq!(stroke_ids(&canvas), vec!["tlo", "napis"]);
    mouse_stroke(
        &mut canvas,
        Point::new(150.0, 320.0),
        Point::new(170.0, 320.0),
        3,
        MouseButton::Left,
    );
    assert_eq!(stroke_ids(&canvas), vec!["tlo"]);

    // ensure_visible shifts viewport so a scene rect clears a keyboard bottom inset.
    let (mut canvas, _) = make_canvas();
    canvas.set_zoom(1.0);
    canvas.set_center_x(400.0);
    canvas.set_center_y(300.0);
    canvas.ensure_visible(Rect::new(100.0, 450.0, 120.0, 40.0), 250.0);
    let bottom_item = canvas.to_item(Point::new(100.0, 490.0)).y;
    assert!(bottom_item <= 600.0 - 250.0 - 7.5);
}
