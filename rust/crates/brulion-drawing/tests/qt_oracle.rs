//! The differential test: every input of `qt_oracle.txt` (written by `oracle/generate.py` from
//! what the C++ drawing module answered: strokes, numbers, LZ-String texts and base64, colours;
//! scenes read and written, payloads, SVGs, drawing files, geometry, edits, merges, the
//! clipboard, backdrops, page ranges, plugin files) gives the same answer here — compared by the
//! SHA-256 of the answer, written in the format `oracle/oracle.cpp` writes. Set
//! BRULION_DRAWING_DUMP to a folder to have the answers that differ written there, and
//! BRULION_DRAWING_MODE to one mode to check only its rows.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::io::Read;
use std::rc::Rc;

use brulion_drawing::backdrop::*;
use brulion_drawing::clipboard::*;
use brulion_drawing::drawingfile::*;
use brulion_drawing::edit::*;
use brulion_drawing::excalidraw::*;
use brulion_drawing::excalidrawmd::*;
use brulion_drawing::geom::{Point, Rect};
use brulion_drawing::geometry::*;
use brulion_drawing::merge::*;
use brulion_drawing::palette::*;

use brulion_drawing::svgwrite::*;
use brulion_drawing::*;
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use sha2::{Digest, Sha256};

const F: char = '\u{1f}';
const R: char = '\u{1e}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn hex_units(u: &[u16]) -> String {
    u.iter().map(|x| format!("{x:04x}")).collect()
}

/// `QString::number(v, 'g', 17)` of the values the palette gives (none is beyond 21, none tiny
/// but zero): the shortest digits Rust writes for them are what 17 significant digits trim to
/// only when they round-trip, so the exact 17 digits are built here.
fn g17(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let s = format!("{:.16e}", v);
    let (mantissa, exponent) = s.split_once('e').expect("exponent");
    let exponent: i32 = exponent.parse().expect("number");
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.trim_end_matches('0');
    let negative = v < 0.0;
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if !(-5..17).contains(&exponent) {
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out += &format!(
            "e{}{:02}",
            if exponent < 0 { '-' } else { '+' },
            exponent.abs()
        );
    } else if exponent < 0 {
        out.push_str("0.");
        out.push_str(&"0".repeat((-exponent - 1) as usize));
        out.push_str(digits);
    } else {
        let point = exponent as usize + 1;
        if digits.len() <= point {
            out.push_str(digits);
            out.push_str(&"0".repeat(point - digits.len()));
        } else {
            out.push_str(&digits[..point]);
            out.push('.');
            out.push_str(&digits[point..]);
        }
    }
    out
}

fn answer(mode: &str, input: &str) -> String {
    let f: Vec<&str> = input.split(F).collect();
    match mode {
        "outline" => {
            let mut o = OutlineOptions {
                size: f[0].parse::<f64>().unwrap_or(0.0) * 4.25,
                ..OutlineOptions::default()
            };
            o.simulate_pressure = f[1] == "1";
            o.last = f[2] == "1";
            let points: Vec<StrokePoint> = f[3..]
                .iter()
                .map(|p| {
                    let c: Vec<f64> = p.split(',').map(|v| v.parse().unwrap_or(0.0)).collect();
                    StrokePoint {
                        x: c[0],
                        y: c[1],
                        pressure: c[2],
                    }
                })
                .collect();
            let outline = stroke_outline(&points, &o);
            format!(
                "{}{F}{}{F}{}",
                outline.len(),
                outline_to_svg_path(&outline, 0.0, 0.0),
                outline_to_svg_path(&outline, 10.5, -3.25)
            )
        }
        "number" => {
            let v: f64 = input.parse().expect("number");
            (0..=4)
                .map(|d| format!("{}{F}", format_number(v, d)))
                .collect()
        }
        "lz" => {
            let units: Vec<u16> = (0..input.len() / 4)
                .map(|i| u16::from_str_radix(&input[4 * i..4 * i + 4], 16).expect("hex"))
                .collect();
            let b64 = lzstring::compress_to_base64_units(&units);
            let back = lzstring::decompress_from_base64_units(&b64, lzstring::MAX_SCENE_BYTES);
            format!("{b64}{F}{}", back.map_or("-".into(), |b| hex_units(&b)))
        }
        "lzd" => {
            let max: usize = f[1].parse().expect("number");
            lzstring::decompress_from_base64_units(f[0], max).map_or("-".into(), |b| hex_units(&b))
        }
        "color" => {
            let c = parse_color(input);
            let mut out = c.map_or("-".into(), |c| {
                format!("{}{F}{}", color_name(c), color_name(dark_rgba(c)))
            });
            out += &format!(
                "{R}{}{F}{}{F}{}{F}{}{F}{}",
                dark_color(input, "brak"),
                display_paper(input, false),
                display_paper(input, true),
                display_rule(false, input),
                display_rule(true, input)
            );
            for opacity in [-5, 0, 30, 40, 81, 100, 130] {
                for dark in [false, true] {
                    let a = display_ink(input, opacity, Tool::Pen, dark);
                    let b = display_ink(input, opacity, Tool::Highlighter, dark);
                    out += &format!("{F}{}/{} {}/{}", a.color, a.opacity, b.color, b.opacity);
                }
            }
            if let Some(c) = c {
                out += &format!(
                    "{R}{}{F}{}{F}{}",
                    g17(luminance(c)),
                    g17(contrast(c, Rgba::new(18, 18, 18, 255))),
                    if is_dark_shade(c) { "1" } else { "0" }
                );
                for opacity in [0, 33, 50, 100] {
                    out += &format!(
                        "{F}{}",
                        color_name(over(c, opacity, Rgba::new(18, 52, 86, 255)))
                    );
                }
            }
            out
        }
        _ => panic!("mode {mode}"),
    }
}

/// The rows of qt_oracle.txt.
const EXPECTED_ROWS: usize = 1714 + 5963;

// ---- The whole module (the modes below): an answer is bytes ----------------------------------

const FB: u8 = 0x1f;
const RB: u8 = 0x1e;
const GB: u8 = 0x1d;

/// The answer being written (as `Out` in oracle.cpp).
#[derive(Default)]
struct Out {
    b: Vec<u8>,
}

impl Out {
    fn s(&mut self, v: &str) -> &mut Self {
        self.b.extend_from_slice(v.as_bytes());
        self
    }
    fn raw(&mut self, v: &[u8]) -> &mut Self {
        self.b.extend_from_slice(v);
        self
    }
    fn c(&mut self, ch: u8) -> &mut Self {
        self.b.push(ch);
        self
    }
    fn f(&mut self) -> &mut Self {
        self.c(FB)
    }
    fn r(&mut self) -> &mut Self {
        self.c(RB)
    }
    fn i(&mut self, v: i64) -> &mut Self {
        self.s(&v.to_string())
    }
    fn n(&mut self, v: f64) -> &mut Self {
        if v.is_nan() {
            self.s("nan")
        } else {
            self.s(&format!("{:016x}", v.to_bits()))
        }
    }
    fn p(&mut self, v: Point) -> &mut Self {
        self.n(v.x).c(b',').n(v.y)
    }
    fn rect(&mut self, v: &Rect) -> &mut Self {
        self.n(v.x).c(b',').n(v.y).c(b',').n(v.w).c(b',').n(v.h)
    }
    fn yes(&mut self, v: bool) -> &mut Self {
        self.c(if v { b'1' } else { b'0' })
    }
    fn list(&mut self, v: &[String]) -> &mut Self {
        self.s(&v.join(","))
    }
    fn obj(&mut self, o: &Object) -> &mut Self {
        self.s(&to_json(&Value::Object(o.clone()), JsonFormat::Compact))
    }
    fn arr(&mut self, a: &[Value]) -> &mut Self {
        self.s(&to_json(&Value::Array(a.to_vec()), JsonFormat::Compact))
    }
}

fn element(o: &mut Out, e: &Element) {
    o.i(e.r#type as i64).f().s(&e.id).f();
    for (k, p) in e.points.iter().enumerate() {
        if k > 0 {
            o.c(b';');
        }
        o.n(p.x).c(b',').n(p.y).c(b',').n(p.pressure);
    }
    o.f()
        .rect(&e.r#box)
        .f()
        .n(e.angle)
        .f()
        .s(&e.color)
        .f()
        .s(&e.fill)
        .f();
    o.i(e.fill_style as i64).f().n(e.width).f();
    o.i(e.stroke_style as i64)
        .f()
        .i(e.roughness.into())
        .f()
        .i(e.opacity.into())
        .f();
    o.i(e.roundness.into()).f().yes(e.locked).f();
    o.list(&e.group_ids)
        .f()
        .list(&e.bound_ids)
        .f()
        .yes(e.simulate_pressure)
        .f();
    o.i(e.tool as i64).f();
    o.i(e.start_arrowhead as i64)
        .f()
        .i(e.end_arrowhead as i64)
        .f()
        .yes(e.elbowed)
        .f();
    o.yes(e.polygon).f();
    o.s(&e.start_bound)
        .f()
        .s(&e.end_bound)
        .f()
        .s(&e.text)
        .f()
        .s(&e.original_text)
        .f();
    o.n(e.font_size).f();
    o.i(e.font_family.into())
        .f()
        .i(e.text_align as i64)
        .f()
        .i(e.vertical_align as i64)
        .f();
    o.n(e.line_height).f();
    o.s(&e.container_id)
        .f()
        .yes(e.auto_resize)
        .f()
        .s(&e.file_id)
        .f()
        .yes(e.flip_x)
        .f();
    o.yes(e.flip_y).f();
    o.i(e.seed.into())
        .f()
        .i(e.version.into())
        .f()
        .i(e.version_nonce.into())
        .f();
    o.i(e.updated).f().obj(&e.element);
}

fn drawing(o: &mut Out, d: &Drawing) {
    for e in &d.strokes {
        element(o, e);
        o.r();
    }
    o.arr(&d.foreign)
        .f()
        .obj(&d.app_state)
        .f()
        .obj(&d.files)
        .f()
        .obj(&d.scene)
        .f();
    o.i(d.background as i64)
        .f()
        .s(&d.paper)
        .f()
        .i(d.theme as i64);
}

/// Field `k` of the split input ("" beyond them, as `QList::value`).
fn fv<'a>(f: &[&'a [u8]], k: usize) -> &'a [u8] {
    f.get(k).copied().unwrap_or(b"")
}

fn text(v: &[u8]) -> String {
    String::from_utf8(v.to_vec()).expect("UTF-8 text")
}

/// `QByteArray::toDouble()` of what the generator writes (0 for anything else).
fn num(v: &[u8]) -> f64 {
    std::str::from_utf8(v)
        .ok()
        .and_then(|t| t.parse().ok())
        .unwrap_or(0.0)
}

fn int(v: &[u8]) -> i64 {
    std::str::from_utf8(v)
        .ok()
        .and_then(|t| t.parse().ok())
        .unwrap_or(0)
}

fn int32(v: &[u8]) -> i32 {
    std::str::from_utf8(v)
        .ok()
        .and_then(|t| t.parse().ok())
        .unwrap_or(0)
}

fn unhex_bytes(v: &[u8]) -> Vec<u8> {
    unhex(std::str::from_utf8(v).expect("hex"))
}

/// A field holding bytes (as oracle.cpp's `bytesOf()`): "h" hex, "t" the bytes themselves, "s"
/// or "e" a scene JSON whose SVG or `.excalidraw` file they are.
fn bytes_of(field: &[u8]) -> Vec<u8> {
    let rest = resolve(field.get(1..).unwrap_or_default());
    match field.first() {
        Some(b'h') => unhex_bytes(&rest),
        Some(b's') => to_svg(&scene_or(&rest), &SvgOptions::default()),
        Some(b'e') => {
            let file = DrawingFile {
                format: FileFormat::Excalidraw,
                ..DrawingFile::default()
            };
            write_drawing_file(&file, &scene_or(&rest), 0, &SvgOptions::default())
        }
        _ => rest,
    }
}

fn id_list(v: &[u8]) -> Vec<String> {
    if v.is_empty() {
        return Vec::new();
    }
    text(v).split(',').map(str::to_owned).collect()
}

fn id_set(v: &[u8]) -> HashSet<String> {
    id_list(v).into_iter().collect()
}

thread_local! {
    /// The inputs of mode "scene" so far: other modes name one as "@<its number>".
    static SCENE_TABLE: RefCell<Vec<Vec<u8>>> = const { RefCell::new(Vec::new()) };
}

fn resolve(field: &[u8]) -> Vec<u8> {
    match field.strip_prefix(b"@") {
        Some(n) => SCENE_TABLE.with_borrow(|t| t.get(int(n) as usize).cloned().unwrap_or_default()),
        None => field.to_vec(),
    }
}

fn scene_or(json: &[u8]) -> Drawing {
    parse_scene(&resolve(json)).unwrap_or_default()
}

/// The stamp oracle.cpp's `stamp()` makes: counted random numbers and ids.
fn stamp(now: i64) -> EditStamp {
    let random = Rc::new(Cell::new(12345u32));
    let ids = Rc::new(Cell::new(0));
    EditStamp {
        now,
        random: Some(Box::new(move || {
            let r = random.get().wrapping_mul(1_103_515_245).wrapping_add(12345);
            random.set(r);
            (r >> 1) | 1
        })),
        new_id: Some(Box::new(move || {
            ids.set(ids.get() + 1);
            format!("n{}", ids.get())
        })),
    }
}

fn path(o: &mut Out, p: &Path) {
    o.s(&path_to_svg(p, 0.0, 0.0)).c(b'|');
    for op in p {
        match *op {
            PathOp::Move(a) => o.i(0).c(b':').p(a),
            PathOp::Line(a) => o.i(1).c(b':').p(a),
            PathOp::Quad(a, b) => o.i(2).c(b':').p(a).c(b':').p(b),
            PathOp::Cubic(a, b, c) => o.i(3).c(b':').p(a).c(b':').p(b).c(b':').p(c),
            PathOp::Close => o.i(4).c(b':'),
        };
        o.c(b' ');
    }
}

fn polylines(o: &mut Out, lines: &[Vec<Point>]) {
    for line in lines {
        for q in line {
            o.p(*q).c(b' ');
        }
        o.c(b'/');
    }
}

fn shape(o: &mut Out, sh: &ElementShape) {
    path(o, &sh.area);
    o.f();
    for l in &sh.hatch {
        o.p(l.p1).c(b'-').p(l.p2).c(b' ');
    }
    o.f().n(sh.hatch_width).f();
    path(o, &sh.ink);
    o.f();
    path(o, &sh.outline);
    o.f();
    for (k, h) in sh.heads.iter().enumerate() {
        path(o, h);
        o.yes(sh.head_filled.get(k).copied().unwrap_or(false))
            .c(b'#');
    }
    o.f().rect(&sh.bounds);
}

fn point_list(v: &[u8]) -> Vec<Point> {
    v.split(|&c| c == b';')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let c: Vec<&[u8]> = p.split(|&c| c == b',').collect();
            Point::new(num(fv(&c, 0)), num(fv(&c, 1)))
        })
        .collect()
}

fn diff(o: &mut Out, d: &ElementDiff) {
    for (k, e) in &d.removed {
        o.i(*k as i64).c(b'@');
        element(o, e);
        o.r();
    }
    o.f();
    for (k, e) in &d.added {
        o.i(*k as i64).c(b'@');
        element(o, e);
        o.r();
    }
    o.f();
    for (a, e) in &d.changed {
        element(o, a);
        o.c(b'>');
        element(o, e);
        o.r();
    }
    o.f()
        .list(&d.order_before)
        .f()
        .list(&d.order_after)
        .f()
        .yes(d.is_empty());
}

fn index_or_minus(i: Option<usize>) -> i64 {
    i.map_or(-1, |i| i as i64)
}

fn props(o: &mut Out, d: &Drawing, ids: &HashSet<String>) {
    for e in &d.strokes {
        o.i(index_or_minus(index_of_element(d, &e.id))).c(b' ');
        o.yes(is_locked(d, e))
            .s(&editable_text(e))
            .c(b' ')
            .yes(holds_label(e))
            .c(b' ');
        o.n(label_max_width(e))
            .c(b' ')
            .p(label_center(e))
            .c(b' ')
            .yes(has_fill(e));
        o.yes(has_thickness(e)).yes(has_dashes(e));
        o.yes(can_round(e))
            .yes(has_heads(e))
            .c(b' ')
            .i(thickness_of(e).into());
        for t in 0..=4 {
            o.c(b' ').n(thickness_width(e, t));
        }
        o.c(b' ').s(&merge_key(e)).r();
    }
    o.i(arrange_units(d, ids) as i64)
        .f()
        .yes(can_group(d, ids))
        .f()
        .yes(can_ungroup(d, ids));
    o.f().i(index_or_minus(index_of_element(d, "nope")));
}

fn element_type(v: &[u8]) -> ElementType {
    use ElementType::*;
    [
        Freedraw, Rectangle, Ellipse, Diamond, Line, Arrow, Text, Image,
    ][int(v) as usize]
}

fn polygon_kind(v: &[u8]) -> PolygonKind {
    use PolygonKind::*;
    [
        Triangle,
        RightTriangle,
        Parallelogram,
        Trapezoid,
        Pentagon,
        Hexagon,
        Star,
        BlockArrow,
        Callout,
        Heart,
        Cloud,
    ][int(v) as usize]
}

fn arrowhead_of(v: &[u8]) -> Arrowhead {
    use Arrowhead::*;
    [
        None,
        Arrow,
        Triangle,
        TriangleOutline,
        Bar,
        Dot,
        Circle,
        CircleOutline,
        Diamond,
        DiamondOutline,
        Other,
    ][int(v) as usize]
}

/// The edits of mode "edit" and "exmd" (as oracle.cpp's `edit()`).
fn edit(
    o: &mut Out,
    d: &mut Drawing,
    a: &[&[u8]],
    s: &EditStamp,
    m: &TextMetrics,
    snapshot: &mut Vec<Element>,
) {
    let op = fv(a, 0);
    o.raw(op).c(b':');
    let ids = || id_set(fv(a, 1));
    match op {
        b"move" => move_elements(d, &ids(), Point::new(num(fv(a, 2)), num(fv(a, 3))), s),
        b"dup" => {
            let out = duplicate_elements(
                d,
                &id_list(fv(a, 1)),
                Point::new(num(fv(a, 2)), num(fv(a, 3))),
                s,
            );
            o.list(&out);
        }
        b"del" => delete_elements(d, &ids(), s),
        b"recolor" => recolor_elements(d, &ids(), &text(fv(a, 2)), s),
        b"reorder" => {
            use Reorder::*;
            let how = [Forward, Backward, ToFront, ToBack][int(fv(a, 2)) as usize];
            reorder_elements(d, &ids(), how, s);
        }
        b"shape" | b"poly" => {
            let st = ShapeStyle {
                color: text(fv(a, 7)),
                width: num(fv(a, 8)),
                rounded: fv(a, 9) == b"1",
            };
            let from = Point::new(num(fv(a, 2)), num(fv(a, 3)));
            let to = Point::new(num(fv(a, 4)), num(fv(a, 5)));
            let constrain = fv(a, 6) == b"1";
            let e = if op == b"shape" {
                new_shape(element_type(fv(a, 1)), from, to, constrain, &st, s)
            } else {
                new_polygon(polygon_kind(fv(a, 1)), from, to, constrain, &st, s)
            };
            element(o, &e);
            d.strokes.push(e);
        }
        b"text" => {
            let st = TextStyle {
                color: text(fv(a, 4)),
                font_size: num(fv(a, 5)),
                font_family: int32(fv(a, 6)),
            };
            let e = new_text(
                Point::new(num(fv(a, 1)), num(fv(a, 2))),
                &text(fv(a, 3)),
                &st,
                m,
                s,
            );
            element(o, &e);
            d.strokes.push(e);
        }
        b"settext" => set_text(d, &text(fv(a, 1)), &text(fv(a, 2)), m, s),
        b"label" => {
            let st = TextStyle {
                color: text(fv(a, 3)),
                font_size: num(fv(a, 4)),
                font_family: int32(fv(a, 5)),
            };
            let id = add_label(d, &text(fv(a, 1)), &text(fv(a, 2)), &st, m, s);
            o.s(&id);
        }
        b"frame" => {
            use Handle::*;
            let handle = [
                TopLeft,
                Top,
                TopRight,
                Right,
                BottomRight,
                Bottom,
                BottomLeft,
                Left,
            ][int(fv(a, 5)) as usize];
            let r = resized_frame(
                &Rect::new(num(fv(a, 1)), num(fv(a, 2)), num(fv(a, 3)), num(fv(a, 4))),
                handle,
                Point::new(num(fv(a, 6)), num(fv(a, 7))),
                fv(a, 8) == b"1",
                num(fv(a, 9)),
            );
            o.rect(&r);
        }
        b"resize" => resize_elements(
            d,
            &ids(),
            &Rect::new(num(fv(a, 2)), num(fv(a, 3)), num(fv(a, 4)), num(fv(a, 5))),
            &Rect::new(num(fv(a, 6)), num(fv(a, 7)), num(fv(a, 8)), num(fv(a, 9))),
            num(fv(a, 10)),
            m,
            s,
        ),
        b"rotate" => rotate_elements(
            d,
            &ids(),
            Point::new(num(fv(a, 2)), num(fv(a, 3))),
            num(fv(a, 4)),
            s,
        ),
        b"flip" => {
            let flip = if int(fv(a, 2)) == 0 {
                Flip::Horizontal
            } else {
                Flip::Vertical
            };
            flip_elements(d, &ids(), flip, Point::new(num(fv(a, 3)), num(fv(a, 4))), s);
        }
        b"style" => {
            use FillStyle as Fs;
            use StrokeStyle as Ss;
            let mask = int(fv(a, 2));
            let mut st = ElementStyle::default();
            if mask & 1 != 0 {
                st.fill = Some(text(fv(a, 3)));
            }
            if mask & 2 != 0 {
                st.fill_style = Some(
                    [Fs::Solid, Fs::Hachure, Fs::CrossHatch, Fs::Zigzag][int(fv(a, 4)) as usize],
                );
            }
            if mask & 4 != 0 {
                st.thickness = Some(int32(fv(a, 5)));
            }
            if mask & 8 != 0 {
                st.stroke_style = Some([Ss::Solid, Ss::Dashed, Ss::Dotted][int(fv(a, 6)) as usize]);
            }
            if mask & 16 != 0 {
                st.opacity = Some(int32(fv(a, 7)));
            }
            if mask & 32 != 0 {
                st.rounded = Some(fv(a, 8) == b"1");
            }
            if mask & 64 != 0 {
                st.font_size = Some(num(fv(a, 9)));
            }
            if mask & 128 != 0 {
                st.start_arrowhead = Some(arrowhead_of(fv(a, 10)));
            }
            if mask & 256 != 0 {
                st.end_arrowhead = Some(arrowhead_of(fv(a, 11)));
            }
            style_elements(d, &ids(), &st, m, s);
        }
        b"group" => {
            let g = group_elements(d, &ids(), s);
            o.s(&g);
        }
        b"ungroup" => ungroup_elements(d, &ids(), s),
        b"align" => {
            use Align::*;
            let how = [Left, Center, Right, Top, Middle, Bottom][int(fv(a, 2)) as usize];
            align_elements(d, &ids(), how, s);
        }
        b"distribute" => {
            let axis = if int(fv(a, 2)) == 0 {
                Distribute::Horizontal
            } else {
                Distribute::Vertical
            };
            distribute_elements(d, &ids(), axis, s);
        }
        b"closure" => {
            let out = selection_closure(d, &id_list(fv(a, 1)));
            o.list(&out);
        }
        b"props" => props(o, d, &ids()),
        b"wrap" => {
            let w = wrap_text(
                &text(fv(a, 1)),
                num(fv(a, 2)),
                int32(fv(a, 3)),
                num(fv(a, 4)),
                m,
            );
            o.s(&w);
        }
        b"measure" => {
            let z = measure_text(
                &text(fv(a, 1)),
                int32(fv(a, 2)),
                num(fv(a, 3)),
                num(fv(a, 4)),
                m,
            );
            o.n(z.width).c(b',').n(z.height);
        }
        b"diff" => {
            let df = diff_elements(snapshot, &d.strokes);
            diff(o, &df);
            let mut b = d.clone();
            let mut back = d.strokes.clone();
            apply_diff(&mut back, &df, false, None);
            b.strokes = back;
            o.f().raw(&scene_json(&b));
            let mut forth = snapshot.clone();
            apply_diff(&mut forth, &df, true, None);
            b.strokes = forth;
            o.f().raw(&scene_json(&b));
            let mut restamped = d.strokes.clone();
            apply_diff(&mut restamped, &df, false, Some(s));
            b.strokes = restamped.clone();
            o.f().raw(&scene_json(&b));
            if fv(a, 1) == b"1" {
                d.strokes = restamped;
            }
            *snapshot = d.strokes.clone();
        }
        _ => {
            o.s("?");
        }
    }
}

fn layout_entries(o: &mut Out, l: &ExcalidrawMarkdown) {
    for t in &l.text_entries {
        o.s(&t.id)
            .c(b',')
            .i(t.from as i64)
            .c(b',')
            .i(t.to as i64)
            .c(b',');
        o.i(t.end as i64).c(b' ');
    }
}

fn new_answer(mode: &str, input: &[u8]) -> Vec<u8> {
    let mut o = Out::default();
    let f: Vec<&[u8]> = input.split(|&c| c == FB).collect();
    match mode {
        "scene" => {
            let json = fv(&f, 0);
            let root = scene_root(json);
            o.yes(root.is_some()).f();
            if let Some(root) = &root {
                for item in root.value("elements").items() {
                    match element_from_json(&item.to_object()) {
                        Some(e) => element(&mut o, &e),
                        None => {
                            o.c(b'-');
                        }
                    }
                    o.r();
                }
            }
            o.f();
            let Some(d) = parse_scene(json) else {
                o.c(b'-');
                return o.b;
            };
            drawing(&mut o, &d);
            let written = scene_json(&d);
            let b = bounds(&d);
            o.f()
                .raw(&written)
                .f()
                .n(b.x)
                .c(b',')
                .rect(&b)
                .f()
                .yes(editable(&d))
                .f();
            match parse_scene(&written) {
                Some(again) => o.raw(&scene_json(&again)),
                None => o.c(b'-'),
            };
            o.f();
            let mut changed = d.clone();
            for e in &mut changed.strokes {
                e.version = if e.version < i32::MAX {
                    e.version + 1
                } else {
                    1
                };
                e.version_nonce = 77;
                e.updated = 1_700_000_000_000;
            }
            o.raw(&scene_json(&changed)).f();
            let mut fresh = d.clone();
            for e in &mut fresh.strokes {
                e.element = Object::new();
            }
            o.raw(&scene_json(&fresh)).f();
            for e in &d.strokes {
                let mut e = e.clone();
                o.obj(&stroke_element(&e)).c(b' ');
                normalize_stroke(&mut e);
                element(&mut o, &e);
                o.r();
            }
            let payload = encode_payload(&written);
            o.f().raw(&payload);
            let back = decode_payload(&payload, 2);
            o.f().yes(back.as_deref() == Some(&written[..]));
            o.b
        }
        "payload" => {
            let bytes = bytes_of(fv(&f, 0));
            match decode_payload(&bytes, int32(fv(&f, 1))) {
                Some(back) => o.raw(&back),
                None => o.c(b'-'),
            };
            o.f();
            let svg = svg_payload(&bytes);
            match &svg {
                Ok(s) => o.raw(s),
                Err(_) => o.c(b'-'),
            };
            o.f().yes(svg == Err(ReadError::Corrupt)).f();
            o.yes(looks_like_excalidraw_svg(&bytes));
            match inflate(&bytes, 1000) {
                Some(v) => o.f().s(&hex(&v)),
                None => o.f().c(b'-'),
            };
            o.f().s(&hex(&deflate(&bytes)));
            o.b
        }
        "svg" => {
            let mut d = scene_or(fv(&f, 0));
            let picture = text(fv(&f, 1));
            let mut options = SvgOptions::default();
            for e in &d.strokes {
                if !e.file_id.is_empty() {
                    options
                        .picture_images
                        .insert(e.file_id.clone(), picture.clone());
                }
            }
            o.rect(&picture_rect(&d)).f();
            for theme in [PaperTheme::Light, PaperTheme::Dark, PaperTheme::Auto] {
                d.theme = theme;
                o.raw(&to_svg(&d, &SvgOptions::default())).f();
                o.raw(&to_svg(&d, &options)).f();
            }
            let preview = preview_drawing(&d);
            o.raw(&to_svg(&preview, &SvgOptions::default())).f();
            for e in &d.strokes {
                o.s(&safe_color(&e.color, "#000")).c(b' ');
                o.s(&safe_data_url(&d.files, &e.file_id)).c(b' ');
                o.s(font_family_css(e.font_family))
                    .yes(is_monospace_family(e.font_family))
                    .r();
            }
            o.s(&safe_image_data_url(&picture));
            o.b
        }
        "file" => {
            let bytes = bytes_of(fv(&f, 0));
            let now = int(fv(&f, 1));
            let file = read_drawing_file(&bytes);
            let plain = read_drawing(&bytes);
            let error = |r: Option<ReadError>| r.map_or(0, |e| e as i64);
            o.i(error(file.as_ref().err().copied())).f();
            o.i(error(plain.as_ref().err().copied()))
                .f()
                .yes(plain.is_ok())
                .f();
            let head = &bytes[..bytes.len().min(HEAD_BYTES)];
            for path in [
                "a.svg",
                "A.SVG",
                "a.excalidraw",
                "a.excalidraw.md",
                "a.MD",
                "a.png",
            ] {
                o.yes(looks_like_drawing_file(path, head));
            }
            o.f().yes(looks_like_excalidraw_markdown(head));
            o.yes(looks_like_excalidraw_json(head));
            o.f();
            for e in embedded_files(&bytes) {
                o.s(&e.file_id).c(b'=').s(&e.link).r();
            }
            o.f();
            let Ok(file) = file else {
                o.c(b'-');
                return o.b;
            };
            o.s(format_name(file.format)).f().yes(file.writable).f();
            o.yes(file.markdown.is_some()).f();
            drawing(&mut o, &file.drawing);
            let none = SvgOptions::default();
            o.f()
                .raw(&write_drawing_file(&file, &file.drawing, now, &none))
                .f();
            o.yes(reads_back(&file, &file.drawing, now)).f();
            o.raw(&markdown_around_scene(&file)).f();
            drawing(&mut o, &preview_drawing(&file.drawing));
            let scene = Value::Object(scene_object(&file.drawing));
            o.f().raw(&stringify_json(&scene, b"\t")).f();
            o.raw(&stringify_json(&scene, b"  "));
            let mut moved = file.drawing.clone();
            let all: HashSet<String> = moved.strokes.iter().map(|e| e.id.clone()).collect();
            move_elements(&mut moved, &all, Point::new(1.0, -1.0), &stamp(now));
            o.f().raw(&write_drawing_file(&file, &moved, now, &none));
            o.b
        }
        "geometry" => {
            let d = scene_or(fv(&f, 0));
            let points = point_list(fv(&f, 1));
            let tolerance = num(fv(&f, 2));
            let lasso = point_list(fv(&f, 3));
            let segment = point_list(fv(&f, 4));
            let hatch = int(fv(&f, 5));
            for e in &d.strokes {
                let a = element_shape(e, true, MAX_HATCH_LINES);
                shape(&mut o, &a);
                o.f();
                shape(&mut o, &element_shape(e, false, MAX_HATCH_LINES));
                o.f();
                shape(&mut o, &element_shape(e, true, hatch.max(0) as usize));
                o.f().rect(&element_bounds(e)).f().p(element_center(e)).f();
                o.rect(&points_rect(&e.points)).f();
                for v in dash_pattern(e) {
                    o.n(v).c(b' ');
                }
                o.f().n(corner_radius(e)).f();
                polylines(&mut o, &flatten(&a.outline, 0.5));
                o.f();
                polylines(&mut o, &flatten(&a.area, 2.0));
                o.f();
                polylines(&mut o, &flatten(&a.ink, 0.1));
                o.f();
                for l in text_lines(e) {
                    o.s(&l.text).c(b'@').p(l.baseline).c(b' ');
                }
                o.f().p(label_center(e)).f().n(label_max_width(e)).f();
                for q in lasso_samples(e) {
                    o.p(q).c(b' ');
                }
                o.f();
                for q in &points {
                    o.yes(hit_test(e, *q, tolerance));
                }
                o.f();
                for w in segment.windows(2) {
                    o.yes(touches_segment(e, w[0], w[1], tolerance));
                }
                o.f().yes(lasso_selects(e, &lasso)).f();
                o.s(&path_to_svg(&a.outline, 3.5, -7.25)).f();
                o.p(rotate_point(e.r#box.top_left(), element_center(e), e.angle))
                    .r();
            }
            o.b
        }
        "geo" => {
            let p = point_list(fv(&f, 1));
            let pv = |k: usize| p.get(k).copied().unwrap_or_default();
            let (head, filled) = arrowhead(arrowhead_of(fv(&f, 0)), pv(0), pv(1), num(fv(&f, 2)));
            path(&mut o, &head);
            o.f().yes(filled).f();
            polylines(&mut o, &flatten(&head, num(fv(&f, 3))));
            o.f().n(segment_distance(pv(0), pv(1), pv(2), pv(3))).f();
            let polygon = point_list(fv(&f, 4));
            for q in &p {
                o.yes(point_in_polygon(*q, &polygon));
            }
            o.f().p(rotate_point(pv(0), pv(1), num(fv(&f, 2))));
            o.b
        }
        "edit" | "exmd" => {
            let now = int(fv(&f, 1));
            let s = stamp(now);
            let m = TextMetrics::default();
            let mut d;
            let mut read = None;
            if mode == "edit" {
                d = scene_or(fv(&f, 0));
            } else {
                match read_excalidraw_markdown(&bytes_of(fv(&f, 0))) {
                    Err(e) => {
                        o.i(e as i64).f().c(b'-');
                        return o.b;
                    }
                    Ok(r) => {
                        o.i(0).f();
                        let l = &r.layout;
                        o.i(l.encoding as i64).f().i(l.scene_from as i64).f();
                        o.i(l.scene_to as i64).f().raw(&l.eol).f();
                        layout_entries(&mut o, l);
                        o.f().arr(&l.tombstones).f().arr(&l.elements).f();
                        d = r.drawing.clone();
                        drawing(&mut o, &d);
                        o.f();
                        read = Some(r);
                    }
                }
            }
            let writable = read
                .as_ref()
                .filter(|r| r.layout.encoding != Encoding::Legacy);
            let mut snapshot = d.strokes.clone();
            for (k, op) in f.iter().enumerate().skip(2) {
                let args: Vec<&[u8]> = op.split(|&c| c == GB).collect();
                edit(&mut o, &mut d, &args, &s, &m, &mut snapshot);
                o.f().raw(&scene_json(&d)).r();
                if let Some(r) = writable {
                    o.raw(&write_excalidraw_markdown(&r.layout, &d, now + k as i64))
                        .r();
                }
            }
            o.f();
            drawing(&mut o, &d);
            if let Some(r) = writable {
                let written = write_excalidraw_markdown(&r.layout, &d, now);
                o.f().raw(&written).f();
                match read_excalidraw_markdown(&written) {
                    Ok(again) => {
                        drawing(&mut o, &again.drawing);
                        layout_entries(&mut o, &again.layout);
                    }
                    Err(_) => {
                        o.c(b'-');
                    }
                }
            }
            o.b
        }
        "merge" => {
            let base = parse_scene(fv(&f, 0));
            let ours = scene_or(fv(&f, 1));
            let theirs = scene_or(fv(&f, 2));
            let b = base.as_ref().map(merge_base).unwrap_or_default();
            let merged = merge(&b, &ours, theirs.clone());
            drawing(&mut o, &merged);
            o.f().raw(&scene_json(&merged)).f();
            let c = merge_counts(&ours, &theirs, &merged);
            for (k, v) in [
                c.ours,
                c.theirs,
                c.common,
                c.only_ours,
                c.only_theirs,
                c.merged,
            ]
            .into_iter()
            .enumerate()
            {
                if k > 0 {
                    o.c(b',');
                }
                o.i(v as i64);
            }
            o.f();
            o.yes(same_drawing(&ours, &theirs))
                .yes(same_drawing(&merged, &theirs));
            o.yes(same_drawing(&merged, &ours));
            o.yes(contains_drawing(&merged, &ours))
                .yes(contains_drawing(&merged, &theirs));
            o.yes(contains_drawing(&ours, &theirs));
            o.yes(contains_drawing(&theirs, &ours)).f();
            for d in [&ours, &theirs, &merged] {
                for e in &d.strokes {
                    o.s(&merge_key(e)).c(b' ');
                }
                o.c(b'/');
            }
            o.f().raw(&scene_json(&merge(&b, &theirs, ours.clone())));
            o.f()
                .raw(&scene_json(&merge(&merge_base(&ours), &ours, theirs)));
            o.b
        }
        "mergefiles" => {
            let base = bytes_of(fv(&f, 0));
            let local = bytes_of(fv(&f, 1));
            let remote = bytes_of(fv(&f, 2));
            let now = int(fv(&f, 3));
            match merge_drawing_files(&base, &local, &remote, now) {
                Some(m) => o.raw(&m),
                None => o.c(b'-'),
            };
            o.f();
            if let (Ok(l), Ok(r)) = (read_drawing_file(&local), read_drawing_file(&remote)) {
                o.yes(keeps_markdown_of(&l, &r))
                    .yes(keeps_markdown_of(&r, &l))
                    .f();
                o.raw(&markdown_around_scene(&l))
                    .f()
                    .raw(&markdown_around_scene(&r));
            }
            o.b
        }
        "clipboard" => {
            let d = scene_or(fv(&f, 0));
            let ids = id_list(fv(&f, 1));
            let at = Point::new(num(fv(&f, 2)), num(fv(&f, 3)));
            let copied = clipboard_json(&d, &ids);
            o.raw(&copied).f();
            for text in [copied.clone(), bytes_of(fv(&f, 4))] {
                let Some(c) = parse_clipboard(&text) else {
                    o.c(b'-').f();
                    continue;
                };
                for e in &c.elements {
                    element(&mut o, e);
                    o.r();
                }
                o.obj(&c.files).c(b' ').i(c.skipped as i64).f();
                let mut into = d.clone();
                let pasted = paste_elements(&mut into, &c, at, &stamp(1_700_000_000_000));
                o.list(&pasted).f().raw(&scene_json(&into)).f();
                drawing(&mut o, &into);
                o.f();
            }
            o.b
        }
        "backdrop" => {
            let d = scene_or(fv(&f, 0));
            let image = BackdropImage {
                bytes: bytes_of(fv(&f, 1)),
                mime_type: text(fv(&f, 2)),
                width: int32(fv(&f, 3)),
                height: int32(fv(&f, 4)),
            };
            let source = BackdropSource {
                path: text(fv(&f, 5)),
                page: int32(fv(&f, 6)),
            };
            o.i(index_or_minus(backdrop_index(&d))).f();
            match backdrop_source(&d) {
                Some(was) => o.s(&was.path).c(b'#').i(was.page.into()),
                None => o.c(b'-'),
            };
            let size = backdrop_scene_size(image.width, image.height);
            o.f()
                .n(size.width)
                .c(b',')
                .n(size.height)
                .f()
                .s(&file_id_of(&image.bytes))
                .f();
            o.s(&data_url(&image)).f();
            o.yes(valid_backdrop_image(&image)).f();
            let mut set = d.clone();
            let done = set_backdrop(&mut set, &image, &source, &stamp(1_700_000_000_000));
            o.yes(done).f().raw(&scene_json(&set)).f();
            drawing(&mut o, &set);
            match backdrop_source(&set) {
                Some(now) => o.f().s(&format!("{}#{}", now.path, now.page)).f(),
                None => o.f().c(b'-').f(),
            };
            let mut removed = d.clone();
            o.yes(remove_backdrop(&mut removed))
                .f()
                .raw(&scene_json(&removed))
                .f();
            o.yes(remove_backdrop(&mut set))
                .f()
                .raw(&scene_json(&set))
                .f();
            match new_drawing_on_backdrop(&image, &source, &stamp(1_700_000_000_001)) {
                Some(fresh) => {
                    drawing(&mut o, &fresh);
                    o.f().raw(&scene_json(&fresh));
                }
                None => {
                    o.c(b'-');
                }
            }
            o.b
        }
        "pages" => {
            let pages = parse_page_ranges(&text(fv(&f, 0)), int32(fv(&f, 1)), int32(fv(&f, 2)));
            for p in &pages {
                o.i((*p).into()).c(b',');
            }
            o.f().s(&format_page_ranges(&pages)).f();
            let given: Vec<i32> = fv(&f, 3)
                .split(|&c| c == b',')
                .filter(|p| !p.is_empty())
                .map(int32)
                .collect();
            o.s(&format_page_ranges(&given)).f();
            for p in parse_page_ranges(&format_page_ranges(&given), 1_000_000, 1_000_000) {
                o.i(p.into()).c(b',');
            }
            o.b
        }
        "stringify" => {
            let v = match brulion_qtjson::parse(&bytes_of(fv(&f, 0))) {
                Ok(Value::Array(a)) => Value::Array(a),
                Ok(Value::Object(m)) => Value::Object(m),
                _ => Value::Object(Object::new()),
            };
            o.raw(&stringify_json(&v, b"\t"))
                .f()
                .raw(&stringify_json(&v, b"  "))
                .f();
            o.raw(&stringify_json(&v, b""));
            o.b
        }
        _ => panic!("mode {mode}"),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The module's fixture (qt_oracle_module.txt.gz) as rows: mode, input, SHA-256 of the answer.
/// The input is kept escaped: "\\xHH" for "\\", control characters and DEL.
fn module_rows() -> Vec<(String, Vec<u8>, String)> {
    let mut text = Vec::new();
    flate2::read::GzDecoder::new(&include_bytes!("qt_oracle_module.txt.gz")[..])
        .read_to_end(&mut text)
        .expect("gzip");
    text.split(|&c| c == b'\n')
        .filter(|l| !l.is_empty())
        .map(|line| {
            let parts: Vec<&[u8]> = line.split(|&c| c == b'\t').collect();
            let [mode, input, expected] = parts[..] else {
                panic!("{}", String::from_utf8_lossy(line));
            };
            let mut bytes = Vec::with_capacity(input.len());
            let mut k = 0;
            while k < input.len() {
                if input[k] == b'\\' {
                    bytes
                        .push(u8::from_str_radix(&text_of(&input[k + 2..k + 4]), 16).expect("hex"));
                    k += 4;
                } else {
                    bytes.push(input[k]);
                    k += 1;
                }
            }
            (text_of(mode), bytes, text_of(expected))
        })
        .collect()
}

fn text_of(v: &[u8]) -> String {
    String::from_utf8(v.to_vec()).expect("ASCII")
}

/// Every row of both fixtures: (mode, input, SHA-256 of the C++'s answer).
fn rows() -> Vec<(String, Vec<u8>, String)> {
    let mut out: Vec<_> = include_str!("qt_oracle.txt")
        .lines()
        .map(|line| {
            let mut parts = line.split('\t');
            let (Some(mode), Some(input), Some(expected)) =
                (parts.next(), parts.next(), parts.next())
            else {
                panic!("{line}");
            };
            (mode.to_owned(), unhex(input), expected.to_owned())
        })
        .collect();
    out.extend(module_rows());
    out
}

const OLD_MODES: [&str; 5] = ["outline", "number", "lz", "lzd", "color"];

/// Modes whose answers print the results of the platform's libm (sin, cos, atan2, … in
/// geometry.rs, edit.rs, stroke.rs). The oracle's hashes were made on x86_64, whose glibc takes
/// FMA variants of those functions; on aarch64 (GitHub's runner, and under qemu, 2026-12-04) 80
/// of the 7677 rows, all of these modes, came out a last bit apart — as the C++ would there.
/// On Linux elsewhere than x86_64 they are counted, not compared. Other systems have another libm
/// altogether (Windows' UCRT: 229 rows apart, in more modes), so the test is left out there.
const LIBM_MODES: [&str; 5] = ["geo", "geometry", "scene", "edit", "exmd"];

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "the oracle's hashes are glibc's libm (LIBM_MODES)"
)]
fn every_input_as_the_cs() {
    let dump = std::env::var("BRULION_DRAWING_DUMP").ok();
    let only = std::env::var("BRULION_DRAWING_MODE").ok();
    let mut differ = Vec::new();
    let mut count = 0;
    let mut libm_rows = 0;
    for (i, (mode, input, expected)) in rows().into_iter().enumerate() {
        count += 1;
        if mode == "scene" {
            SCENE_TABLE.with_borrow_mut(|t| t.push(input.clone()));
        }
        if only.as_deref().is_some_and(|m| m != mode) {
            continue;
        }
        let got = if OLD_MODES.contains(&mode.as_str()) {
            answer(&mode, &String::from_utf8(input.clone()).expect("UTF-8")).into_bytes()
        } else {
            new_answer(&mode, &input)
        };
        if sha256_hex(&got) != expected {
            if cfg!(not(target_arch = "x86_64")) && LIBM_MODES.contains(&mode.as_str()) {
                libm_rows += 1;
                continue;
            }
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).expect("dump folder");
                std::fs::write(format!("{dir}/{i:05}.txt"), &got).expect("dump");
            }
            differ.push(format!(
                "{i:05} {mode} {:?}",
                String::from_utf8_lossy(&input)
                    .chars()
                    .take(100)
                    .collect::<String>()
            ));
        }
    }
    assert_eq!(count, EXPECTED_ROWS);
    if libm_rows > 0 {
        eprintln!("{libm_rows} rows of {LIBM_MODES:?} not compared: the oracle is x86_64's");
    }
    assert!(
        differ.is_empty(),
        "{} of {count} differ:\n{}",
        differ.len(),
        differ
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
