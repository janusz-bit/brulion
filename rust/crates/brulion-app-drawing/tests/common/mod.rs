#![allow(dead_code)]

use std::rc::Rc;

use brulion_app_drawing::backdrops::{PreparedBackdrop, encode_backdrop};
use brulion_app_drawing::canvas::{
    DrawingCanvas, LoadStatus, Modifiers, MouseButton, MouseButtons, MouseEvent, PointerDevice,
    TabletEvent, TabletEventKind, TabletPointerType, TouchEvent, TouchPoint, TouchPointState,
};
use brulion_app_drawing::host::FakeDrawingHost;
use brulion_app_drawing::render::Color;
use brulion_drawing::backdrop::BackdropSource;
use brulion_drawing::drawingfile::read_drawing_file;
use brulion_drawing::excalidraw::{encode_payload, scene_json};
use brulion_drawing::geom::{Point, Rect, Size};
use brulion_drawing::model::{Drawing, Element, ElementType, PaperTheme, StrokePoint};
use brulion_drawing::svgwrite::{SvgOptions, to_svg};
use brulion_qt::base64;
use brulion_qtjson::{Object, Value};
use brulion_util::pixels::{Pixels, encoded_png, from_straight_rgba};

pub const TEST_EPOCH_MS: i64 = 1_761_568_000_000;

pub fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../../tests/data/drawing/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read fixture {path}: {e}"))
}

pub fn make_canvas() -> (DrawingCanvas, Rc<FakeDrawingHost>) {
    let host = Rc::new(FakeDrawingHost::new());
    host.set_now_ms(TEST_EPOCH_MS);
    host.set_monotonic_ms(1_000);
    let mut canvas = DrawingCanvas::new(host.clone());
    canvas.set_size(Size::new(800.0, 600.0));
    assert_eq!(canvas.load(&[]), LoadStatus::Ok);
    canvas.take_events();
    (canvas, host)
}

pub fn mouse_event(pos: Point, button: MouseButton, buttons: MouseButtons) -> MouseEvent {
    MouseEvent {
        item_pos: pos,
        global_pos: pos,
        timestamp_ms: 0,
        button,
        buttons,
        device: PointerDevice::Mouse,
        pointer_type: TabletPointerType::Pen,
        modifiers: Modifiers::default(),
    }
}

pub fn mouse_stroke(
    canvas: &mut DrawingCanvas,
    from: Point,
    to: Point,
    steps: usize,
    button: MouseButton,
) {
    mouse_stroke_mod(canvas, from, to, steps, button, Modifiers::default());
}

pub fn mouse_stroke_mod(
    canvas: &mut DrawingCanvas,
    from: Point,
    to: Point,
    steps: usize,
    button: MouseButton,
    modifiers: Modifiers,
) {
    let held = match button {
        MouseButton::Left => MouseButtons::left(),
        MouseButton::Right => MouseButtons::right(),
        MouseButton::Middle => MouseButtons::middle(),
        MouseButton::Extra3 => MouseButtons::extra3(),
        _ => MouseButtons::none(),
    };
    let mut press = mouse_event(from, button, held);
    press.modifiers = modifiers;
    canvas.mouse_press(&press);
    let n = steps.max(1);
    for i in 1..=n {
        let t = i as f64 / n as f64;
        let p = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        let mut mv = mouse_event(p, MouseButton::None, held);
        mv.modifiers = modifiers;
        canvas.mouse_move(&mv);
    }
    let mut rel = mouse_event(to, button, MouseButtons::none());
    rel.modifiers = modifiers;
    canvas.mouse_release(&rel);
}

pub fn mouse_click(canvas: &mut DrawingCanvas, pos: Point) {
    mouse_click_mod(canvas, pos, Modifiers::default());
}

pub fn mouse_click_mod(canvas: &mut DrawingCanvas, pos: Point, modifiers: Modifiers) {
    let mut press = mouse_event(pos, MouseButton::Left, MouseButtons::left());
    press.modifiers = modifiers;
    canvas.mouse_press(&press);
    let mut rel = mouse_event(pos, MouseButton::Left, MouseButtons::none());
    rel.modifiers = modifiers;
    canvas.mouse_release(&rel);
}

#[allow(clippy::too_many_arguments)]
pub fn stylus_stroke(
    canvas: &mut DrawingCanvas,
    from: Point,
    to: Point,
    steps: usize,
    p0: f64,
    p1: f64,
    pointer_type: TabletPointerType,
    buttons: MouseButtons,
) {
    let mut ts = 100u64;
    canvas.handle_tablet(&TabletEvent {
        kind: TabletEventKind::Press,
        item_pos: from,
        global_pos: from,
        timestamp_ms: ts,
        pointer_type,
        buttons,
        pressure: p0,
        modifiers: Modifiers::default(),
        on_top: true,
        inside_item: true,
    });
    let n = steps.max(1);
    for i in 1..=n {
        ts += 8;
        let t = i as f64 / n as f64;
        let p = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        canvas.handle_tablet(&TabletEvent {
            kind: TabletEventKind::Move,
            item_pos: p,
            global_pos: p,
            timestamp_ms: ts,
            pointer_type,
            buttons,
            pressure: p0 + (p1 - p0) * t,
            modifiers: Modifiers::default(),
            on_top: true,
            inside_item: true,
        });
    }
    ts += 8;
    canvas.handle_tablet(&TabletEvent {
        kind: TabletEventKind::Release,
        item_pos: to,
        global_pos: to,
        timestamp_ms: ts,
        pointer_type,
        buttons: MouseButtons::none(),
        pressure: 0.0,
        modifiers: Modifiers::default(),
        on_top: true,
        inside_item: true,
    });
}

pub fn stylus_path(canvas: &mut DrawingCanvas, points: &[Point]) {
    let Some(&first) = points.first() else {
        return;
    };
    let mut ts = 200u64;
    canvas.handle_tablet(&TabletEvent {
        kind: TabletEventKind::Press,
        item_pos: first,
        global_pos: first,
        timestamp_ms: ts,
        pointer_type: TabletPointerType::Pen,
        buttons: MouseButtons::left(),
        pressure: 0.5,
        modifiers: Modifiers::default(),
        on_top: true,
        inside_item: true,
    });
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        for k in 1..=6 {
            ts += 8;
            let t = f64::from(k) / 6.0;
            let p = Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            canvas.handle_tablet(&TabletEvent {
                kind: TabletEventKind::Move,
                item_pos: p,
                global_pos: p,
                timestamp_ms: ts,
                pointer_type: TabletPointerType::Pen,
                buttons: MouseButtons::left(),
                pressure: 0.5,
                modifiers: Modifiers::default(),
                on_top: true,
                inside_item: true,
            });
        }
    }
    let last = *points.last().expect("non-empty points");
    ts += 8;
    canvas.handle_tablet(&TabletEvent {
        kind: TabletEventKind::Release,
        item_pos: last,
        global_pos: last,
        timestamp_ms: ts,
        pointer_type: TabletPointerType::Pen,
        buttons: MouseButtons::none(),
        pressure: 0.0,
        modifiers: Modifiers::default(),
        on_top: true,
        inside_item: true,
    });
}

pub fn touch_drag(canvas: &mut DrawingCanvas, from: Point, to: Point, steps: usize) {
    canvas.touch(&TouchEvent {
        cancelled: false,
        points: vec![TouchPoint {
            id: 1,
            state: TouchPointState::Pressed,
            item_pos: from,
        }],
        modifiers: Modifiers::default(),
    });
    let n = steps.max(1);
    for i in 1..=n {
        let t = i as f64 / n as f64;
        let p = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        canvas.touch(&TouchEvent {
            cancelled: false,
            points: vec![TouchPoint {
                id: 1,
                state: TouchPointState::Updated,
                item_pos: p,
            }],
            modifiers: Modifiers::default(),
        });
    }
    canvas.touch(&TouchEvent {
        cancelled: false,
        points: vec![TouchPoint {
            id: 1,
            state: TouchPointState::Released,
            item_pos: to,
        }],
        modifiers: Modifiers::default(),
    });
}

pub fn stroke_ids(canvas: &DrawingCanvas) -> Vec<String> {
    canvas
        .current_drawing()
        .strokes
        .iter()
        .map(|s| s.id.clone())
        .collect()
}

pub fn element_by_id<'a>(canvas: &'a DrawingCanvas, id: &str) -> Option<&'a Element> {
    canvas.current_drawing().strokes.iter().find(|e| e.id == id)
}

pub fn strokes_file(ids: &[&str], bg: &str) -> Vec<u8> {
    let mut d = Drawing {
        background: brulion_drawing::model::background_from_name(bg),
        ..Drawing::default()
    };
    for &id in ids {
        let first = id.chars().next().unwrap_or('a') as u32;
        let y = 50.0 + 60.0 * f64::from(first.saturating_sub('a' as u32));
        d.strokes.push(Element {
            id: id.to_owned(),
            points: vec![
                StrokePoint {
                    x: 100.0,
                    y,
                    pressure: 0.5,
                },
                StrokePoint {
                    x: 300.0,
                    y,
                    pressure: 0.5,
                },
            ],
            ..Element::default()
        });
    }
    to_svg(&d, &SvgOptions::default())
}

pub fn ink_file(theme: PaperTheme) -> Vec<u8> {
    let d = Drawing {
        theme,
        strokes: vec![Element {
            id: "kreska".to_owned(),
            points: vec![
                StrokePoint {
                    x: 100.0,
                    y: 100.0,
                    pressure: 0.5,
                },
                StrokePoint {
                    x: 300.0,
                    y: 100.0,
                    pressure: 0.5,
                },
            ],
            ..Element::default()
        }],
        ..Drawing::default()
    };
    to_svg(&d, &SvgOptions::default())
}

/// A drawing of shapes matching `shapesFile()` in `tst_drawingcanvas.cpp`:
/// - locked grey square `tlo` (40, 500, 60x60)
/// - red rectangle `prostokat` (100, 100, 200x100, width 4)
/// - filled blue ellipse `elipsa` (400, 100, 100x100)
/// - text `napis` `"Zażółć"` (100, 300, 140x41.4, size 36)
pub fn shapes_file() -> Vec<u8> {
    let r = Element {
        r#type: ElementType::Rectangle,
        id: "prostokat".to_owned(),
        r#box: Rect::new(100.0, 100.0, 200.0, 100.0),
        color: "#e03131".to_owned(),
        width: 4.0,
        ..Element::default()
    };
    let e = Element {
        r#type: ElementType::Ellipse,
        id: "elipsa".to_owned(),
        r#box: Rect::new(400.0, 100.0, 100.0, 100.0),
        color: "#1f2430".to_owned(),
        width: 2.0,
        fill: "#a5d8ff".to_owned(),
        ..Element::default()
    };
    let locked = Element {
        r#type: ElementType::Rectangle,
        id: "tlo".to_owned(),
        r#box: Rect::new(40.0, 500.0, 60.0, 60.0),
        color: "#868e96".to_owned(),
        width: 4.0,
        locked: true,
        ..Element::default()
    };
    let t = Element {
        r#type: ElementType::Text,
        id: "napis".to_owned(),
        r#box: Rect::new(100.0, 300.0, 140.0, 41.4),
        text: "Zażółć".to_owned(),
        original_text: "Zażółć".to_owned(),
        font_size: 36.0,
        line_height: 1.15,
        color: "#1f2430".to_owned(),
        ..Element::default()
    };
    let d = Drawing {
        strokes: vec![locked, r, e, t],
        ..Drawing::default()
    };
    to_svg(&d, &SvgOptions::default())
}

pub fn load_shapes_in_view(canvas: &mut DrawingCanvas) {
    assert_eq!(canvas.load(&shapes_file()), LoadStatus::Ok);
    let cx = canvas.center_x();
    let cy = canvas.center_y();
    canvas.set_center_x(cx - 60.0);
    canvas.set_center_y(cy - 120.0);
    canvas.take_events();
}

pub fn select_rectangle(canvas: &mut DrawingCanvas) {
    load_shapes_in_view(canvas);
    canvas.set_tool("select");
    canvas.select(&["prostokat".to_owned()]);
    assert_eq!(canvas.selection_count(), 1);
    canvas.take_events();
}

pub fn solid_pixels(width: u32, height: u32, color: Color) -> Pixels {
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for _ in 0..(width as usize * height as usize) {
        rgba.extend_from_slice(&[color.r, color.g, color.b, color.a]);
    }
    from_straight_rgba(width, height, rgba)
}

pub fn make_backdrop(
    color: Color,
    width: u32,
    height: u32,
    path: &str,
    page: i32,
) -> (PreparedBackdrop, Pixels) {
    let pixels = solid_pixels(width, height, color);
    let image = encode_backdrop(&pixels, |_, _| None);
    let prepared = PreparedBackdrop {
        image,
        source: BackdropSource {
            path: path.to_owned(),
            page,
        },
        name: "slajd".to_owned(),
        error: None,
        svg: None,
    };
    (prepared, pixels)
}

pub fn unreadable_svg(mut svg: Vec<u8>) -> Vec<u8> {
    let start_marker = b"<!-- payload-start -->";
    let end_marker = b"<!-- payload-end -->";
    let from = svg
        .windows(start_marker.len())
        .position(|w| w == start_marker)
        .expect("payload-start")
        + start_marker.len();
    let to = svg
        .windows(end_marker.len())
        .position(|w| w == end_marker)
        .expect("payload-end");
    svg.splice(from..to, "@@@ zepsute ąę".bytes());
    svg
}

pub fn foreign_picture_svg() -> Vec<u8> {
    let mut obj = Object::new();
    obj.insert("type", "embeddable");
    obj.insert("id", "strona łąki");
    obj.insert("x", 10);
    obj.insert("y", 10);
    obj.insert("width", 40);
    obj.insert("height", 40);
    obj.insert("link", "https://example.org/łąka");
    let d = Drawing {
        foreign: vec![Value::Object(obj)],
        ..Drawing::default()
    };
    let png = encoded_png(&solid_pixels(8, 8, Color::rgb(0xff, 0x88, 0x00)));
    let payload = encode_payload(&scene_json(&d));
    let mut out = Vec::new();
    out.extend_from_slice(
        b"<svg version=\"1.1\" xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 120 60\" width=\"120\" height=\"60\"><!-- svg-source:excalidraw --><metadata><!-- payload-type:application/vnd.excalidraw+json --><!-- payload-version:2 --><!-- payload-start -->",
    );
    out.extend_from_slice(&payload);
    out.extend_from_slice(
        b"<!-- payload-end --></metadata><rect x=\"0\" y=\"0\" width=\"120\" height=\"60\" fill=\"#ffffff\"/><image x=\"10\" y=\"10\" width=\"40\" height=\"40\" preserveAspectRatio=\"none\" xlink:href=\"data:image/png;base64,",
    );
    out.extend_from_slice(base64::encode(&png).as_bytes());
    out.extend_from_slice(
        b"\"/><path d=\"M60,30 L110,30\" stroke=\"#1e1e1e\" stroke-width=\"8\" fill=\"none\"/></svg>",
    );
    out
}

pub fn app_state_of(svg: &[u8]) -> Object {
    read_drawing_file(svg)
        .expect("valid drawing")
        .drawing
        .app_state
}
