mod common;

use brulion_app_drawing::canvas::{
    CanvasEvent, DrawingCanvas, HIGHLIGHTER_OPACITY, LoadStatus, MAX_ZOOM, MIN_ZOOM, Modifiers,
    MouseButton, MouseButtons, MouseEvent, NativeZoomEvent, PointerDevice, TabletEvent,
    TabletEventKind, TabletPointerType, TouchEvent, TouchPoint, TouchPointState, WheelEvent,
};
use brulion_app_drawing::render::Color;
use brulion_drawing::geom::{Point, Size};
use brulion_drawing::model::Tool;
use brulion_drawing::stroke::{outline_options, stroke_outline};

use common::{
    TEST_EPOCH_MS, make_canvas, mouse_click, mouse_event, mouse_stroke, strokes_file,
    stylus_stroke, touch_drag,
};

#[test]
fn mouse_draws_and_undoes_and_clicks_a_dot() {
    let (mut canvas, _) = make_canvas();
    mouse_stroke(
        &mut canvas,
        Point::new(100.0, 100.0),
        Point::new(300.0, 160.0),
        20,
        MouseButton::Left,
    );
    assert_eq!(canvas.stroke_count(), 1);
    assert!(canvas.modified());
    assert!(canvas.can_undo());
    let events = canvas.take_events();
    assert_eq!(
        events
            .iter()
            .filter(|e| **e == CanvasEvent::ContentChanged)
            .count(),
        1
    );
    let s = &canvas.current_drawing().strokes[0];
    assert!(s.simulate_pressure);
    assert_eq!(s.tool, Tool::Pen);
    assert_eq!(s.id.len(), 21);
    assert_eq!(s.updated, TEST_EPOCH_MS);
    assert_eq!(s.points[0].x, 100.0);
    assert_eq!(s.points[0].y, 100.0);
    assert_eq!(s.points.last().unwrap().x, 300.0);
    assert!(!canvas.stylus_seen());

    canvas.undo();
    assert_eq!(canvas.stroke_count(), 0);
    assert!(canvas.can_redo());
    canvas.redo();
    assert_eq!(canvas.stroke_count(), 1);

    // A click is a dot.
    mouse_click(&mut canvas, Point::new(400.0, 400.0));
    assert_eq!(canvas.stroke_count(), 2);
    assert_eq!(canvas.current_drawing().strokes[1].points.len(), 1);
}

#[test]
fn stylus_draws_with_pressure_and_widens_line() {
    let (mut canvas, _) = make_canvas();
    stylus_stroke(
        &mut canvas,
        Point::new(100.0, 300.0),
        Point::new(500.0, 320.0),
        30,
        0.1,
        0.9,
        TabletPointerType::Pen,
        MouseButtons::left(),
    );
    assert_eq!(canvas.stroke_count(), 1);
    assert!(canvas.stylus_seen());
    let s = &canvas.current_drawing().strokes[0];
    assert!(!s.simulate_pressure);
    assert!(s.points[0].pressure < 0.2);
    assert!(s.points.last().unwrap().pressure > 0.8);

    let opts = outline_options(s.width, s.simulate_pressure, true);
    let outline = stroke_outline(&s.points, &opts);
    let height_near = |x: f64| {
        let mut lo = 1e9_f64;
        let mut hi = -1e9_f64;
        for &(px, py) in &outline {
            if (px - x).abs() < 8.0 {
                lo = lo.min(py);
                hi = hi.max(py);
            }
        }
        hi - lo
    };
    assert!(height_near(460.0) > height_near(150.0) * 1.5);

    // Mouse still draws cleanly afterwards (no stuck grab).
    mouse_click(&mut canvas, Point::new(700.0, 500.0));
    assert_eq!(canvas.stroke_count(), 2);
}

#[test]
fn stylus_without_pressure_change_falls_back_to_simulated_pressure() {
    let (mut canvas, _) = make_canvas();
    stylus_stroke(
        &mut canvas,
        Point::new(100.0, 300.0),
        Point::new(500.0, 300.0),
        20,
        1.0,
        1.0,
        TabletPointerType::Pen,
        MouseButtons::left(),
    );
    assert_eq!(canvas.stroke_count(), 1);
    assert!(canvas.current_drawing().strokes[0].simulate_pressure);
}

#[test]
fn eraser_end_and_barrel_button_erase() {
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
        Point::new(100.0, 300.0),
        Point::new(300.0, 300.0),
        10,
        MouseButton::Left,
    );
    assert_eq!(canvas.stroke_count(), 2);
    canvas.mark_saved(&[]);

    // Pen turned over crosses the first line only.
    stylus_stroke(
        &mut canvas,
        Point::new(200.0, 50.0),
        Point::new(200.0, 150.0),
        10,
        0.5,
        0.5,
        TabletPointerType::Eraser,
        MouseButtons::left(),
    );
    assert_eq!(canvas.stroke_count(), 1);
    assert_eq!(canvas.current_drawing().strokes[0].points[0].y, 300.0);
    assert!(canvas.modified());
    canvas.undo();
    assert_eq!(canvas.stroke_count(), 2);

    // Barrel button (Right) erases too, whatever the tool.
    stylus_stroke(
        &mut canvas,
        Point::new(250.0, 250.0),
        Point::new(250.0, 350.0),
        10,
        0.5,
        0.5,
        TabletPointerType::Pen,
        MouseButtons {
            left: true,
            right: true,
            ..MouseButtons::none()
        },
    );
    assert_eq!(canvas.stroke_count(), 1);
}

#[test]
fn eraser_end_of_browser_pen_and_qt_for_android() {
    let (mut canvas, _) = make_canvas();
    // Browser pen: Extra3 erases.
    stylus_stroke(
        &mut canvas,
        Point::new(100.0, 200.0),
        Point::new(400.0, 200.0),
        20,
        0.2,
        0.8,
        TabletPointerType::Pen,
        MouseButtons::left(),
    );
    assert_eq!(canvas.stroke_count(), 1);
    stylus_stroke(
        &mut canvas,
        Point::new(250.0, 120.0),
        Point::new(250.0, 280.0),
        12,
        0.5,
        0.5,
        TabletPointerType::Pen,
        MouseButtons::extra3(),
    );
    assert_eq!(canvas.stroke_count(), 0);
    canvas.undo();
    assert_eq!(canvas.stroke_count(), 1);
    // On empty paper it draws nothing.
    stylus_stroke(
        &mut canvas,
        Point::new(100.0, 450.0),
        Point::new(400.0, 450.0),
        12,
        0.3,
        0.9,
        TabletPointerType::Pen,
        MouseButtons::extra3(),
    );
    assert_eq!(canvas.stroke_count(), 1);
    // Extra3 + Left together.
    stylus_stroke(
        &mut canvas,
        Point::new(300.0, 120.0),
        Point::new(300.0, 280.0),
        12,
        0.5,
        0.5,
        TabletPointerType::Pen,
        MouseButtons {
            left: true,
            extra3: true,
            ..MouseButtons::none()
        },
    );
    assert_eq!(canvas.stroke_count(), 0);

    // Qt for Android pointer types: raw 1 = AndroidPen, raw 3 = AndroidEraser.
    assert_eq!(
        TabletPointerType::from_qt_pointer_type(1, false),
        TabletPointerType::AndroidPen
    );
    assert_eq!(
        TabletPointerType::from_qt_pointer_type(3, false),
        TabletPointerType::AndroidEraser
    );
    assert_eq!(
        TabletPointerType::from_qt_pointer_type(0, true),
        TabletPointerType::Eraser
    );
    stylus_stroke(
        &mut canvas,
        Point::new(100.0, 200.0),
        Point::new(400.0, 200.0),
        20,
        0.2,
        0.8,
        TabletPointerType::AndroidPen,
        MouseButtons::left(),
    );
    stylus_stroke(
        &mut canvas,
        Point::new(100.0, 400.0),
        Point::new(400.0, 400.0),
        20,
        0.2,
        0.8,
        TabletPointerType::AndroidPen,
        MouseButtons::left(),
    );
    assert_eq!(canvas.stroke_count(), 2);
    assert!(!canvas.current_drawing().strokes[0].simulate_pressure);
    stylus_stroke(
        &mut canvas,
        Point::new(250.0, 150.0),
        Point::new(250.0, 250.0),
        10,
        0.5,
        0.5,
        TabletPointerType::AndroidEraser,
        MouseButtons::left(),
    );
    assert_eq!(canvas.stroke_count(), 1);
    assert_eq!(canvas.current_drawing().strokes[0].points[0].y, 400.0);
    stylus_stroke(
        &mut canvas,
        Point::new(250.0, 350.0),
        Point::new(250.0, 450.0),
        10,
        0.5,
        0.5,
        TabletPointerType::AndroidPen,
        MouseButtons::extra3(),
    );
    assert_eq!(canvas.stroke_count(), 0);
}

#[test]
fn release_keeps_the_pressure() {
    for &(p0, p1, simulated) in &[(0.2, 0.9, false), (1.0, 1.0, true), (0.4, 0.4, true)] {
        let (mut canvas, _) = make_canvas();
        let mut ts = 100u64;
        canvas.handle_tablet(&TabletEvent {
            kind: TabletEventKind::Press,
            item_pos: Point::new(100.0, 300.0),
            global_pos: Point::new(100.0, 300.0),
            timestamp_ms: ts,
            pointer_type: TabletPointerType::Pen,
            buttons: MouseButtons::left(),
            pressure: p0,
            modifiers: Modifiers::default(),
            on_top: true,
            inside_item: true,
        });
        for i in 1..=20 {
            ts += 8;
            let pos = Point::new(100.0 + 15.0 * f64::from(i), 300.0);
            canvas.handle_tablet(&TabletEvent {
                kind: TabletEventKind::Move,
                item_pos: pos,
                global_pos: pos,
                timestamp_ms: ts,
                pointer_type: TabletPointerType::Pen,
                buttons: MouseButtons::left(),
                pressure: p0 + (p1 - p0) * f64::from(i) / 20.0,
                modifiers: Modifiers::default(),
                on_top: true,
                inside_item: true,
            });
        }
        ts += 8;
        canvas.handle_tablet(&TabletEvent {
            kind: TabletEventKind::Release,
            item_pos: Point::new(402.0, 301.0),
            global_pos: Point::new(402.0, 301.0),
            timestamp_ms: ts,
            pointer_type: TabletPointerType::Pen,
            buttons: MouseButtons::none(),
            pressure: 0.0,
            modifiers: Modifiers::default(),
            on_top: true,
            inside_item: true,
        });
        assert_eq!(canvas.stroke_count(), 1);
        let s = &canvas.current_drawing().strokes[0];
        assert_eq!(s.simulate_pressure, simulated);
        assert_eq!(s.points.last().unwrap().x, 402.0);
        if !simulated {
            assert!(s.points.last().unwrap().pressure >= 0.85);
            assert!(s.points[0].pressure <= 0.25);
        }
    }
}

#[test]
fn eraser_tool_with_mouse_and_highlighter() {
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
    canvas.set_tool("eraser");
    mouse_stroke(
        &mut canvas,
        Point::new(150.0, 50.0),
        Point::new(150.0, 250.0),
        20,
        MouseButton::Left,
    );
    assert_eq!(canvas.stroke_count(), 0);
    canvas.undo();
    assert_eq!(canvas.stroke_count(), 2);
    // Erasing nothing adds no history step.
    let can_redo_before = canvas.can_redo();
    mouse_stroke(
        &mut canvas,
        Point::new(600.0, 500.0),
        Point::new(650.0, 550.0),
        5,
        MouseButton::Left,
    );
    assert_eq!(canvas.stroke_count(), 2);
    assert_eq!(canvas.can_redo(), can_redo_before);

    // Highlighter uses fixed pressure 0.5 and HIGHLIGHTER_OPACITY.
    let (mut canvas, _) = make_canvas();
    canvas.set_tool("highlighter");
    canvas.set_color(Color::rgb(0xff, 0xd4, 0x3b));
    canvas.set_pen_width(5.0);
    stylus_stroke(
        &mut canvas,
        Point::new(100.0, 100.0),
        Point::new(400.0, 100.0),
        20,
        0.2,
        1.0,
        TabletPointerType::Pen,
        MouseButtons::left(),
    );
    assert_eq!(canvas.stroke_count(), 1);
    let s = &canvas.current_drawing().strokes[0];
    assert_eq!(s.tool, Tool::Highlighter);
    assert_eq!(s.opacity, HIGHLIGHTER_OPACITY);
    assert!(!s.simulate_pressure);
    assert!(s.points.iter().all(|p| p.pressure == 0.5));
    assert_eq!(s.color, "#ffd43b");
    assert_eq!(s.width, 5.0);
}

#[test]
fn popup_over_canvas_and_windows_synthesized_mouse_ignored() {
    let (mut canvas, _) = make_canvas();
    // Popup on top: on_top == false -> tablet press rejected, nothing drawn.
    assert!(!canvas.handle_tablet(&TabletEvent {
        kind: TabletEventKind::Press,
        item_pos: Point::new(100.0, 100.0),
        global_pos: Point::new(100.0, 100.0),
        timestamp_ms: 100,
        pointer_type: TabletPointerType::Pen,
        buttons: MouseButtons::left(),
        pressure: 0.5,
        modifiers: Modifiers::default(),
        on_top: false,
        inside_item: true,
    }));
    assert_eq!(canvas.stroke_count(), 0);

    // Windows synthesized mouse messages from the pen are ignored.
    let mut ts = 1000u64;
    let p0 = Point::new(100.0, 100.0);
    canvas.handle_tablet(&TabletEvent {
        kind: TabletEventKind::Press,
        item_pos: p0,
        global_pos: p0,
        timestamp_ms: ts,
        pointer_type: TabletPointerType::Pen,
        buttons: MouseButtons::left(),
        pressure: 0.4,
        modifiers: Modifiers::default(),
        on_top: true,
        inside_item: true,
    });
    canvas.mouse_press(&MouseEvent {
        item_pos: p0,
        global_pos: p0,
        timestamp_ms: ts,
        button: MouseButton::Left,
        buttons: MouseButtons::left(),
        ..MouseEvent::default()
    });
    for i in 1..=10 {
        ts += 8;
        let p = Point::new(100.0 + 20.0 * f64::from(i), 100.0);
        canvas.handle_tablet(&TabletEvent {
            kind: TabletEventKind::Move,
            item_pos: p,
            global_pos: p,
            timestamp_ms: ts,
            pointer_type: TabletPointerType::Pen,
            buttons: MouseButtons::left(),
            pressure: 0.4 + f64::from(i) * 0.04,
            modifiers: Modifiers::default(),
            on_top: true,
            inside_item: true,
        });
        canvas.mouse_move(&MouseEvent {
            item_pos: p,
            global_pos: p,
            timestamp_ms: ts,
            button: MouseButton::None,
            buttons: MouseButtons::left(),
            ..MouseEvent::default()
        });
    }
    ts += 8;
    let end = Point::new(300.0, 100.0);
    canvas.handle_tablet(&TabletEvent {
        kind: TabletEventKind::Release,
        item_pos: end,
        global_pos: end,
        timestamp_ms: ts,
        pointer_type: TabletPointerType::Pen,
        buttons: MouseButtons::none(),
        pressure: 0.0,
        modifiers: Modifiers::default(),
        on_top: true,
        inside_item: true,
    });
    canvas.mouse_release(&MouseEvent {
        item_pos: end,
        global_pos: end,
        timestamp_ms: ts,
        button: MouseButton::Left,
        buttons: MouseButtons::none(),
        ..MouseEvent::default()
    });
    assert_eq!(canvas.stroke_count(), 1);
    assert!(!canvas.current_drawing().strokes[0].simulate_pressure);

    // Real mouse a moment later elsewhere draws a second stroke.
    canvas.mouse_press(&MouseEvent {
        item_pos: Point::new(600.0, 500.0),
        global_pos: Point::new(600.0, 500.0),
        timestamp_ms: ts + 2000,
        button: MouseButton::Left,
        buttons: MouseButtons::left(),
        ..MouseEvent::default()
    });
    canvas.mouse_release(&MouseEvent {
        item_pos: Point::new(650.0, 520.0),
        global_pos: Point::new(650.0, 520.0),
        timestamp_ms: ts + 2010,
        button: MouseButton::Left,
        buttons: MouseButtons::none(),
        ..MouseEvent::default()
    });
    assert_eq!(canvas.stroke_count(), 2);
}

#[test]
fn finger_draws_or_pans_and_pinch_zooms() {
    for finger_draws in [true, false] {
        let (mut canvas, _) = make_canvas();
        canvas.set_finger_draws(finger_draws);
        let c0 = canvas.center();
        touch_drag(
            &mut canvas,
            Point::new(200.0, 200.0),
            Point::new(300.0, 260.0),
            12,
        );
        assert_eq!(canvas.stroke_count(), usize::from(finger_draws));
        if finger_draws {
            assert_eq!(canvas.center(), c0);
            assert!(canvas.current_drawing().strokes[0].simulate_pressure);
        } else {
            assert_eq!(canvas.center(), c0 - Point::new(100.0, 60.0));
        }
    }

    // Pinch cancels a freshly begun finger stroke and zooms about the midpoint.
    let (mut canvas, _) = make_canvas();
    canvas.set_finger_draws(true);
    canvas.touch(&TouchEvent {
        cancelled: false,
        points: vec![TouchPoint {
            id: 1,
            state: TouchPointState::Pressed,
            item_pos: Point::new(300.0, 300.0),
        }],
        modifiers: Modifiers::default(),
    });
    canvas.touch(&TouchEvent {
        cancelled: false,
        points: vec![
            TouchPoint {
                id: 1,
                state: TouchPointState::Updated,
                item_pos: Point::new(302.0, 301.0),
            },
            TouchPoint {
                id: 2,
                state: TouchPointState::Pressed,
                item_pos: Point::new(500.0, 300.0),
            },
        ],
        modifiers: Modifiers::default(),
    });
    for i in 1..=10 {
        let d = 10.0 * f64::from(i);
        canvas.touch(&TouchEvent {
            cancelled: false,
            points: vec![
                TouchPoint {
                    id: 1,
                    state: TouchPointState::Updated,
                    item_pos: Point::new(302.0 - d, 301.0),
                },
                TouchPoint {
                    id: 2,
                    state: TouchPointState::Updated,
                    item_pos: Point::new(500.0 + d, 300.0),
                },
            ],
            modifiers: Modifiers::default(),
        });
    }
    canvas.touch(&TouchEvent {
        cancelled: false,
        points: vec![
            TouchPoint {
                id: 1,
                state: TouchPointState::Released,
                item_pos: Point::new(202.0, 301.0),
            },
            TouchPoint {
                id: 2,
                state: TouchPointState::Released,
                item_pos: Point::new(600.0, 300.0),
            },
        ],
        modifiers: Modifiers::default(),
    });
    assert_eq!(canvas.stroke_count(), 0);
    assert!(canvas.zoom() > 1.8 && canvas.zoom() < 2.2);
    let scene = canvas.to_scene(Point::new(401.0, 300.5));
    assert!((scene.x - 401.0).abs() < 3.0);
}

#[test]
fn mouse_buttons_wheel_and_native_zoom_move_paper() {
    let (mut canvas, _) = make_canvas();
    let c0 = canvas.center();
    mouse_stroke(
        &mut canvas,
        Point::new(300.0, 300.0),
        Point::new(350.0, 320.0),
        5,
        MouseButton::Middle,
    );
    assert_eq!(canvas.center(), c0 - Point::new(50.0, 20.0));
    mouse_stroke(
        &mut canvas,
        Point::new(300.0, 300.0),
        Point::new(250.0, 300.0),
        5,
        MouseButton::Right,
    );
    assert_eq!(canvas.center(), c0 - Point::new(0.0, 20.0));

    canvas.set_pan_mode(true);
    mouse_stroke(
        &mut canvas,
        Point::new(300.0, 300.0),
        Point::new(300.0, 400.0),
        5,
        MouseButton::Left,
    );
    canvas.set_pan_mode(false);
    assert_eq!(canvas.stroke_count(), 0);
    assert_eq!(canvas.center(), c0 - Point::new(0.0, 120.0));

    // Wheel scrolls; Shift+wheel scrolls sideways; Ctrl+wheel zooms at pointer.
    assert!(canvas.wheel(&WheelEvent {
        item_pos: Point::new(400.0, 300.0),
        pixel_delta: Point::default(),
        angle_delta: Point::new(0.0, -120.0),
        modifiers: Modifiers::default(),
    }));
    assert!(canvas.settle_timer_active());
    assert_eq!(canvas.center_y(), c0.y - 120.0 + 48.0);

    let cx_before = canvas.center_x();
    assert!(canvas.wheel(&WheelEvent {
        item_pos: Point::new(400.0, 300.0),
        pixel_delta: Point::default(),
        angle_delta: Point::new(0.0, -120.0),
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    }));
    assert_eq!(canvas.center_x(), cx_before + 48.0);

    let under = canvas.to_scene(Point::new(200.0, 100.0));
    assert!(canvas.wheel(&WheelEvent {
        item_pos: Point::new(200.0, 100.0),
        pixel_delta: Point::default(),
        angle_delta: Point::new(0.0, 240.0),
        modifiers: Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    }));
    assert!(canvas.zoom() > 1.3);
    let after = canvas.to_scene(Point::new(200.0, 100.0));
    assert!((after.x - under.x).abs() < 0.01 && (after.y - under.y).abs() < 0.01);

    // Native zoom gesture.
    let zoom_before = canvas.zoom();
    assert!(canvas.native_zoom(&NativeZoomEvent {
        item_pos: Point::new(200.0, 100.0),
        value: 0.25,
    }));
    assert!(canvas.zoom() > zoom_before);
    canvas.fire_settle_timer();
    assert!(!canvas.settle_timer_active());

    // Zoom clamps to [MIN_ZOOM, MAX_ZOOM].
    canvas.zoom_by(1000.0, None);
    assert_eq!(canvas.zoom(), MAX_ZOOM);
    canvas.zoom_by(0.000_001, None);
    assert_eq!(canvas.zoom(), MIN_ZOOM);
}

#[test]
fn palm_rejection_and_pen_takeover() {
    for &(palm, finger_draws) in &[
        ("tap", false),
        ("tap", true),
        ("two", false),
        ("two", true),
        ("slide", false),
        ("stays", false),
        ("stays", true),
    ] {
        let (mut canvas, _) = make_canvas();
        canvas.set_finger_draws(finger_draws);
        let centre = canvas.center();
        let mut ts = 100u64;
        let send_pen = |c: &mut DrawingCanvas,
                        kind: TabletEventKind,
                        pos: Point,
                        buttons: MouseButtons,
                        pressure: f64,
                        t: &mut u64| {
            *t += 8;
            c.handle_tablet(&TabletEvent {
                kind,
                item_pos: pos,
                global_pos: pos,
                timestamp_ms: *t,
                pointer_type: TabletPointerType::Pen,
                buttons,
                pressure,
                modifiers: Modifiers::default(),
                on_top: true,
                inside_item: true,
            });
        };
        send_pen(
            &mut canvas,
            TabletEventKind::Press,
            Point::new(100.0, 300.0),
            MouseButtons::left(),
            0.3,
            &mut ts,
        );
        for i in 1..=10 {
            send_pen(
                &mut canvas,
                TabletEventKind::Move,
                Point::new(100.0 + 10.0 * f64::from(i), 300.0),
                MouseButtons::left(),
                0.3 + 0.02 * f64::from(i),
                &mut ts,
            );
        }
        match palm {
            "tap" => {
                canvas.touch(&TouchEvent {
                    cancelled: false,
                    points: vec![TouchPoint {
                        id: 1,
                        state: TouchPointState::Pressed,
                        item_pos: Point::new(600.0, 500.0),
                    }],
                    modifiers: Modifiers::default(),
                });
                canvas.touch(&TouchEvent {
                    cancelled: false,
                    points: vec![TouchPoint {
                        id: 1,
                        state: TouchPointState::Released,
                        item_pos: Point::new(600.0, 500.0),
                    }],
                    modifiers: Modifiers::default(),
                });
            }
            "two" => {
                canvas.touch(&TouchEvent {
                    cancelled: false,
                    points: vec![
                        TouchPoint {
                            id: 1,
                            state: TouchPointState::Pressed,
                            item_pos: Point::new(600.0, 500.0),
                        },
                        TouchPoint {
                            id: 2,
                            state: TouchPointState::Pressed,
                            item_pos: Point::new(660.0, 520.0),
                        },
                    ],
                    modifiers: Modifiers::default(),
                });
                for i in 1..=5 {
                    let d = 10.0 * f64::from(i);
                    canvas.touch(&TouchEvent {
                        cancelled: false,
                        points: vec![
                            TouchPoint {
                                id: 1,
                                state: TouchPointState::Updated,
                                item_pos: Point::new(600.0 - d, 500.0),
                            },
                            TouchPoint {
                                id: 2,
                                state: TouchPointState::Updated,
                                item_pos: Point::new(660.0 + d, 520.0),
                            },
                        ],
                        modifiers: Modifiers::default(),
                    });
                }
                canvas.touch(&TouchEvent {
                    cancelled: false,
                    points: vec![
                        TouchPoint {
                            id: 1,
                            state: TouchPointState::Released,
                            item_pos: Point::new(550.0, 500.0),
                        },
                        TouchPoint {
                            id: 2,
                            state: TouchPointState::Released,
                            item_pos: Point::new(710.0, 520.0),
                        },
                    ],
                    modifiers: Modifiers::default(),
                });
            }
            _ => {
                canvas.touch(&TouchEvent {
                    cancelled: false,
                    points: vec![TouchPoint {
                        id: 1,
                        state: TouchPointState::Pressed,
                        item_pos: Point::new(600.0, 500.0),
                    }],
                    modifiers: Modifiers::default(),
                });
                for i in 1..=5 {
                    canvas.touch(&TouchEvent {
                        cancelled: false,
                        points: vec![TouchPoint {
                            id: 1,
                            state: TouchPointState::Updated,
                            item_pos: Point::new(
                                600.0 + 8.0 * f64::from(i),
                                500.0 + 4.0 * f64::from(i),
                            ),
                        }],
                        modifiers: Modifiers::default(),
                    });
                }
                if palm == "slide" {
                    canvas.touch(&TouchEvent {
                        cancelled: false,
                        points: vec![TouchPoint {
                            id: 1,
                            state: TouchPointState::Released,
                            item_pos: Point::new(640.0, 520.0),
                        }],
                        modifiers: Modifiers::default(),
                    });
                }
            }
        }
        for i in 11..=30 {
            send_pen(
                &mut canvas,
                TabletEventKind::Move,
                Point::new(100.0 + 10.0 * f64::from(i), 300.0),
                MouseButtons::left(),
                0.3 + 0.02 * f64::from(i) / 3.0,
                &mut ts,
            );
        }
        send_pen(
            &mut canvas,
            TabletEventKind::Release,
            Point::new(400.0, 300.0),
            MouseButtons::none(),
            0.0,
            &mut ts,
        );
        if palm == "stays" {
            for i in 6..=12 {
                canvas.touch(&TouchEvent {
                    cancelled: false,
                    points: vec![TouchPoint {
                        id: 1,
                        state: TouchPointState::Updated,
                        item_pos: Point::new(
                            600.0 + 8.0 * f64::from(i),
                            500.0 + 4.0 * f64::from(i),
                        ),
                    }],
                    modifiers: Modifiers::default(),
                });
            }
            canvas.touch(&TouchEvent {
                cancelled: false,
                points: vec![TouchPoint {
                    id: 1,
                    state: TouchPointState::Released,
                    item_pos: Point::new(696.0, 548.0),
                }],
                modifiers: Modifiers::default(),
            });
        }

        assert_eq!(canvas.stroke_count(), 1);
        let s = &canvas.current_drawing().strokes[0];
        assert!(s.points.iter().all(|p| (p.y - 300.0).abs() < 0.5));
        assert!(s.points.last().unwrap().x > 390.0);
        assert!(!s.simulate_pressure);
        assert_eq!(canvas.center(), centre);
        assert_eq!(canvas.zoom(), 1.0);
        assert!(!canvas.busy());

        // After the hand lifts, touch works again.
        touch_drag(
            &mut canvas,
            Point::new(200.0, 450.0),
            Point::new(300.0, 500.0),
            10,
        );
        assert_eq!(canvas.stroke_count(), if finger_draws { 2 } else { 1 });
        if !finger_draws {
            assert_eq!(canvas.center(), centre - Point::new(100.0, 50.0));
        }
    }

    // Pen takes over from palm (whether palm was panning or had just begun a stroke).
    for finger_draws in [false, true] {
        let (mut canvas, _) = make_canvas();
        canvas.set_finger_draws(finger_draws);
        let centre = canvas.center();
        canvas.touch(&TouchEvent {
            cancelled: false,
            points: vec![TouchPoint {
                id: 1,
                state: TouchPointState::Pressed,
                item_pos: Point::new(600.0, 500.0),
            }],
            modifiers: Modifiers::default(),
        });
        canvas.touch(&TouchEvent {
            cancelled: false,
            points: vec![TouchPoint {
                id: 1,
                state: TouchPointState::Updated,
                item_pos: Point::new(601.0, 500.0),
            }],
            modifiers: Modifiers::default(),
        });
        stylus_stroke(
            &mut canvas,
            Point::new(100.0, 300.0),
            Point::new(400.0, 300.0),
            20,
            0.2,
            0.8,
            TabletPointerType::Pen,
            MouseButtons::left(),
        );
        for i in 1..=5 {
            canvas.touch(&TouchEvent {
                cancelled: false,
                points: vec![TouchPoint {
                    id: 1,
                    state: TouchPointState::Updated,
                    item_pos: Point::new(601.0 + 10.0 * f64::from(i), 500.0),
                }],
                modifiers: Modifiers::default(),
            });
        }
        canvas.touch(&TouchEvent {
            cancelled: false,
            points: vec![TouchPoint {
                id: 1,
                state: TouchPointState::Released,
                item_pos: Point::new(651.0, 500.0),
            }],
            modifiers: Modifiers::default(),
        });
        assert_eq!(canvas.stroke_count(), 1);
        let s = &canvas.current_drawing().strokes[0];
        assert!((s.points[0].y - 300.0).abs() < 0.5);
        assert!(!s.simulate_pressure);
        assert!((canvas.center_x() - centre.x).abs() <= 1.01);
        assert_eq!(canvas.center_y(), centre.y);
    }
}

#[test]
fn palm_does_not_erase_with_pen() {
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
        Point::new(500.0, 500.0),
        Point::new(700.0, 500.0),
        10,
        MouseButton::Left,
    );
    assert_eq!(canvas.stroke_count(), 2);
    canvas.handle_tablet(&TabletEvent {
        kind: TabletEventKind::Press,
        item_pos: Point::new(200.0, 50.0),
        global_pos: Point::new(200.0, 50.0),
        timestamp_ms: 100,
        pointer_type: TabletPointerType::Eraser,
        buttons: MouseButtons::left(),
        pressure: 0.5,
        modifiers: Modifiers::default(),
        on_top: true,
        inside_item: true,
    });
    canvas.handle_tablet(&TabletEvent {
        kind: TabletEventKind::Move,
        item_pos: Point::new(200.0, 80.0),
        global_pos: Point::new(200.0, 80.0),
        timestamp_ms: 108,
        pointer_type: TabletPointerType::Eraser,
        buttons: MouseButtons::left(),
        pressure: 0.5,
        modifiers: Modifiers::default(),
        on_top: true,
        inside_item: true,
    });
    canvas.touch(&TouchEvent {
        cancelled: false,
        points: vec![TouchPoint {
            id: 1,
            state: TouchPointState::Pressed,
            item_pos: Point::new(600.0, 500.0),
        }],
        modifiers: Modifiers::default(),
    });
    canvas.touch(&TouchEvent {
        cancelled: false,
        points: vec![TouchPoint {
            id: 1,
            state: TouchPointState::Updated,
            item_pos: Point::new(610.0, 500.0),
        }],
        modifiers: Modifiers::default(),
    });
    canvas.handle_tablet(&TabletEvent {
        kind: TabletEventKind::Move,
        item_pos: Point::new(200.0, 150.0),
        global_pos: Point::new(200.0, 150.0),
        timestamp_ms: 116,
        pointer_type: TabletPointerType::Eraser,
        buttons: MouseButtons::left(),
        pressure: 0.5,
        modifiers: Modifiers::default(),
        on_top: true,
        inside_item: true,
    });
    canvas.touch(&TouchEvent {
        cancelled: false,
        points: vec![TouchPoint {
            id: 1,
            state: TouchPointState::Released,
            item_pos: Point::new(610.0, 500.0),
        }],
        modifiers: Modifiers::default(),
    });
    canvas.handle_tablet(&TabletEvent {
        kind: TabletEventKind::Release,
        item_pos: Point::new(200.0, 150.0),
        global_pos: Point::new(200.0, 150.0),
        timestamp_ms: 124,
        pointer_type: TabletPointerType::Eraser,
        buttons: MouseButtons::none(),
        pressure: 0.0,
        modifiers: Modifiers::default(),
        on_top: true,
        inside_item: true,
    });
    assert_eq!(canvas.stroke_count(), 1);
    assert_eq!(canvas.current_drawing().strokes[0].points[0].y, 500.0);
}

#[test]
fn preview_is_not_interactive_and_fits_content() {
    let (mut canvas, _) = make_canvas();
    assert_eq!(
        canvas.load(&strokes_file(&["a", "b", "c"], "plain")),
        LoadStatus::Ok
    );
    canvas.take_events();
    canvas.set_interactive(false);
    assert!(!canvas.interactive());
    assert!(canvas.cursor().is_none());
    assert!(
        canvas
            .take_events()
            .contains(&CanvasEvent::InteractiveChanged)
    );

    let in_view = |c: &DrawingCanvas| {
        let b = c.content_bounds();
        let a = c.to_item(b.top_left());
        let z = c.to_item(b.bottom_right());
        a.x >= -0.5 && a.y >= -0.5 && z.x <= c.size().width + 0.5 && z.y <= c.size().height + 0.5
    };
    let centred = |c: &DrawingCanvas| {
        let mid = c.to_item(c.content_bounds().center());
        (mid.x - c.size().width / 2.0).abs() < 0.5 && (mid.y - c.size().height / 2.0).abs() < 0.5
    };

    canvas.set_size(Size::new(300.0, 160.0));
    assert!(in_view(&canvas));
    assert!(canvas.zoom() < 1.0);
    assert!(centred(&canvas));

    canvas.set_size(Size::new(120.0, 300.0));
    assert!(in_view(&canvas));
    assert!(centred(&canvas));

    canvas.set_size(Size::new(300.0, 160.0));
    assert_eq!(
        canvas.load(&strokes_file(&["a", "b", "c"], "plain")),
        LoadStatus::Ok
    );
    assert!(in_view(&canvas));

    let center0 = canvas.center();
    let zoom0 = canvas.zoom();
    assert!(!canvas.mouse_press(&mouse_event(
        Point::new(20.0, 20.0),
        MouseButton::Left,
        MouseButtons::left(),
    )));
    assert!(!canvas.handle_tablet(&TabletEvent {
        kind: TabletEventKind::Press,
        item_pos: Point::new(30.0, 40.0),
        global_pos: Point::new(30.0, 40.0),
        timestamp_ms: 100,
        pointer_type: TabletPointerType::Pen,
        buttons: MouseButtons::left(),
        pressure: 0.5,
        modifiers: Modifiers::default(),
        on_top: true,
        inside_item: true,
    }));
    assert!(!canvas.touch(&TouchEvent {
        cancelled: false,
        points: vec![TouchPoint {
            id: 1,
            state: TouchPointState::Pressed,
            item_pos: Point::new(60.0, 60.0),
        }],
        modifiers: Modifiers::default(),
    }));
    assert!(!canvas.wheel(&WheelEvent {
        item_pos: Point::new(150.0, 80.0),
        pixel_delta: Point::default(),
        angle_delta: Point::new(0.0, -240.0),
        modifiers: Modifiers::default(),
    }));
    assert!(!canvas.native_zoom(&NativeZoomEvent {
        item_pos: Point::new(150.0, 80.0),
        value: 0.5,
    }));
    assert_eq!(canvas.stroke_count(), 3);
    assert!(!canvas.modified());
    assert!(!canvas.can_undo());
    assert!(!canvas.busy());
    assert!(!canvas.stylus_seen());
    assert_eq!(canvas.center(), center0);
    assert_eq!(canvas.zoom(), zoom0);

    // Interactive again: mouse draws.
    canvas.set_interactive(true);
    assert!(canvas.interactive());
    assert!(canvas.cursor().is_some());
    mouse_stroke(
        &mut canvas,
        Point::new(20.0, 150.0),
        Point::new(280.0, 150.0),
        10,
        MouseButton::Left,
    );
    assert_eq!(canvas.stroke_count(), 4);
}

#[test]
fn stylus_mouse_event_and_ungrab_finish_cleanly() {
    let (mut canvas, _) = make_canvas();
    let press = MouseEvent {
        item_pos: Point::new(100.0, 100.0),
        global_pos: Point::new(100.0, 100.0),
        timestamp_ms: 50,
        button: MouseButton::Left,
        buttons: MouseButtons::left(),
        device: PointerDevice::Stylus,
        pointer_type: TabletPointerType::Pen,
        modifiers: Modifiers::default(),
    };
    assert!(canvas.mouse_press(&press));
    assert!(canvas.stylus_seen());
    assert!(canvas.busy());
    canvas.mouse_move(&MouseEvent {
        item_pos: Point::new(250.0, 100.0),
        global_pos: Point::new(250.0, 100.0),
        timestamp_ms: 60,
        button: MouseButton::None,
        buttons: MouseButtons::left(),
        device: PointerDevice::Stylus,
        pointer_type: TabletPointerType::Pen,
        modifiers: Modifiers::default(),
    });
    canvas.mouse_ungrab();
    assert!(!canvas.busy());
    assert_eq!(canvas.stroke_count(), 1);

    // Stylus right-button via mouse event erases the stroke.
    assert!(canvas.mouse_press(&MouseEvent {
        item_pos: Point::new(175.0, 60.0),
        global_pos: Point::new(175.0, 60.0),
        timestamp_ms: 80,
        button: MouseButton::Right,
        buttons: MouseButtons::right(),
        device: PointerDevice::Stylus,
        pointer_type: TabletPointerType::Pen,
        modifiers: Modifiers::default(),
    }));
    assert!(canvas.mouse_move(&MouseEvent {
        item_pos: Point::new(175.0, 140.0),
        global_pos: Point::new(175.0, 140.0),
        timestamp_ms: 90,
        button: MouseButton::None,
        buttons: MouseButtons::right(),
        device: PointerDevice::Stylus,
        pointer_type: TabletPointerType::Pen,
        modifiers: Modifiers::default(),
    }));
    canvas.mouse_ungrab();
    assert_eq!(canvas.stroke_count(), 0);
}
