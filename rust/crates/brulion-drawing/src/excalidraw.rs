//! The Excalidraw format of drawings (`drawing/excalidraw.h`): the scene's JSON (a `.excalidraw`
//! file) and the scene embedded in an SVG as excalidraw.com's "Export → SVG → Embed scene" writes
//! it (`<!-- payload-type:application/vnd.excalidraw+json -->…<!-- payload-start -->BASE64
//! <!-- payload-end -->`, the base64 of `{"version":"1","encoding":"bstring","compressed":true,
//! "encoded":"…"}` whose `encoded` holds the zlib-compressed scene one character per byte).
//!
//! Elements read and not changed since are written back as they were read (every field Brulion
//! does not model kept), byte for byte as Qt's `QJsonDocument` writes them (R8).

use std::collections::{HashMap, HashSet};
use std::io::Write as _;

use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_util::strings::utf16_cmp;

use crate::edit::holds_label;
use crate::geom::{Rect, qmax, qmin};
use crate::model::*;
use brulion_qtjson::qt_double;

/// `text` as a JSON string, or null when it is empty (the C++'s `nullOr`).
fn string_or_null(text: &str) -> Value {
    if text.is_empty() {
        Value::Null
    } else {
        Value::from(text)
    }
}

/// Largest scene read (decompressed), and largest payload looked at.
pub const MAX_SCENE_BYTES: usize = 32 * 1024 * 1024;
/// Most JSON arrays and objects a scene may have.
pub const MAX_SCENE_CONTAINERS: usize = 500_000;
/// The scene's `source` Brulion writes.
pub const SCENE_SOURCE: &str = "https://github.com/janusz-bit/brulion";
/// How much of a file [`looks_like_excalidraw_svg`] needs to see.
pub const HEAD_BYTES: usize = 4096;

const PAYLOAD_TYPE: &[u8] = b"payload-type:application/vnd.excalidraw+json";
const PAYLOAD_VERSION: &[u8] = b"<!-- payload-version:";
const PAYLOAD_START: &[u8] = b"<!-- payload-start -->";
const PAYLOAD_END: &[u8] = b"<!-- payload-end -->";

/// `QByteArrayView::indexOf(needle, from)`.
pub(crate) fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from > hay.len() {
        return None;
    }
    if needle.is_empty() {
        return Some(from);
    }
    hay[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| i + from)
}

fn finite(v: &Value) -> bool {
    v.is_double() && v.to_double().is_finite()
}

/// The arrays and objects of a JSON text, counted before it is parsed (an upper bound).
pub(crate) fn containers(json: &[u8]) -> usize {
    json.iter().filter(|&&c| c == b'[' || c == b'{').count()
}

fn is_scene(root: &Object) -> bool {
    root.value("type").as_str() == Some("excalidraw")
        && (!root.contains_key("elements") || root.value("elements").is_array())
}

/// JSON.stringify's escaping of a string whose characters are bytes.
fn append_byte_string_json(out: &mut Vec<u8>, bytes: &[u8]) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.reserve(bytes.len() + bytes.len() / 8 + 2);
    out.push(b'"');
    for &b in bytes {
        match b {
            b'"' => out.extend_from_slice(b"\\\""),
            b'\\' => out.extend_from_slice(b"\\\\"),
            8 => out.extend_from_slice(b"\\b"),
            12 => out.extend_from_slice(b"\\f"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\t' => out.extend_from_slice(b"\\t"),
            b if b < 0x20 => {
                out.extend_from_slice(b"\\u00");
                out.push(HEX[usize::from(b >> 4)]);
                out.push(HEX[usize::from(b & 0xf)]);
            }
            b => out.push(b),
        }
    }
    out.push(b'"');
}

fn unwrap_payload(json: Vec<u8>) -> Option<Vec<u8>> {
    if containers(&json) > MAX_SCENE_CONTAINERS + 1 {
        return None;
    }
    let doc = parse(&json).ok()?;
    let o = doc.as_object()?;
    if !o.contains_key("encoded") {
        return (o.value("type").as_str() == Some("excalidraw")).then_some(json);
    }
    if o.value("encoding").as_str() != Some("bstring") {
        return None;
    }
    let encoded = o.value("encoded").to_qstring();
    let mut bytes = Vec::with_capacity(encoded.len());
    for c in encoded.chars() {
        let u = u32::from(c);
        if u > 0xff {
            return None;
        }
        bytes.push(u as u8);
    }
    if o.value("compressed").to_bool() {
        return inflate(&bytes, MAX_SCENE_BYTES);
    }
    Some(bytes)
}

fn number(e: &Object, key: &str, fallback: f64) -> f64 {
    let v = e.value(key);
    if finite(v) { v.to_double() } else { fallback }
}

fn string_or(e: &Object, key: &str, fallback: &str) -> String {
    e.value(key).as_str().unwrap_or(fallback).to_owned()
}

fn fill_style_from(name: &str) -> FillStyle {
    match name {
        "hachure" => FillStyle::Hachure,
        "cross-hatch" => FillStyle::CrossHatch,
        "zigzag" => FillStyle::Zigzag,
        _ => FillStyle::Solid,
    }
}

fn stroke_style_from(name: &str) -> StrokeStyle {
    match name {
        "dashed" => StrokeStyle::Dashed,
        "dotted" => StrokeStyle::Dotted,
        _ => StrokeStyle::Solid,
    }
}

fn arrowhead_from(v: &Value) -> Arrowhead {
    if v.is_null() || v.is_undefined() {
        return Arrowhead::None;
    }
    match v.as_str().unwrap_or("") {
        "arrow" => Arrowhead::Arrow,
        "triangle" => Arrowhead::Triangle,
        "triangle_outline" => Arrowhead::TriangleOutline,
        "bar" => Arrowhead::Bar,
        "dot" => Arrowhead::Dot,
        "circle" => Arrowhead::Circle,
        "circle_outline" => Arrowhead::CircleOutline,
        "diamond" => Arrowhead::Diamond,
        "diamond_outline" => Arrowhead::DiamondOutline,
        _ => Arrowhead::Other,
    }
}

fn text_align_from(name: &str) -> TextAlign {
    match name {
        "center" => TextAlign::Center,
        "right" => TextAlign::Right,
        _ => TextAlign::Left,
    }
}

fn vertical_align_from(name: &str) -> VerticalAlign {
    match name {
        "middle" => VerticalAlign::Middle,
        "bottom" => VerticalAlign::Bottom,
        _ => VerticalAlign::Top,
    }
}

fn string_list(v: &Value) -> Vec<String> {
    v.items()
        .iter()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

fn in_reach(v: f64) -> bool {
    v.abs() <= COORDINATE_LIMIT
}

/// The points of a freedraw, line or arrow element in scene coordinates (`None`: broken or far
/// away).
fn points_from(
    points: &[Value],
    x: f64,
    y: f64,
    pressures: &[Value],
    real_pressure: bool,
) -> Option<Vec<StrokePoint>> {
    let mut out = Vec::with_capacity(points.len());
    for (i, p) in points.iter().enumerate() {
        let p = p.items();
        if p.len() < 2 || !finite(&p[0]) || !finite(&p[1]) {
            return None;
        }
        let mut pressure = 0.5;
        if real_pressure {
            let v = pressures.get(i).unwrap_or(&Value::Undefined);
            if !finite(v) {
                return None;
            }
            pressure = qclamp(v.to_double(), 0.0, 1.0);
        }
        let point = StrokePoint {
            x: x + p[0].to_double(),
            y: y + p[1].to_double(),
            pressure,
        };
        if !in_reach(point.x) || !in_reach(point.y) {
            return None;
        }
        out.push(point);
    }
    Some(out)
}

/// Writes a freedraw's, line's or arrow's points: `x`, `y`, `points` relative to them, `width`,
/// `height`. Gives the relative points.
fn write_points(e: &mut Object, points: &[StrokePoint]) -> Vec<Value> {
    let x0 = points.first().map_or(0.0, |p| p.x);
    let y0 = points.first().map_or(0.0, |p| p.y);
    let mut out = Vec::with_capacity(points.len());
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (0.0, 0.0, 0.0, 0.0);
    for p in points {
        let dx = round2(p.x - x0);
        let dy = round2(p.y - y0);
        min_x = qmin(min_x, dx);
        max_x = qmax(max_x, dx);
        min_y = qmin(min_y, dy);
        max_y = qmax(max_y, dy);
        out.push(Value::Array(vec![qt_double(dx), qt_double(dy)]));
    }
    e.insert("x", qt_double(round2(x0)));
    e.insert("y", qt_double(round2(y0)));
    e.insert("width", qt_double(round2(max_x - min_x)));
    e.insert("height", qt_double(round2(max_y - min_y)));
    e.insert("points", Value::Array(out.clone()));
    out
}

/// A freedraw's `pressures` (none when simulated).
fn pressures_json(s: &Element) -> Value {
    let mut out = Vec::new();
    if !s.simulate_pressure {
        for p in &s.points {
            out.push(qt_double(
                (qclamp(p.pressure, 0.0, 1.0) * 1000.0).round() / 1000.0,
            ));
        }
    }
    Value::Array(out)
}

/// An Excalidraw element Brulion draws, or `None`: the element then stays foreign.
pub fn element_from_json(e: &Object) -> Option<Element> {
    let t = element_type_from_name(e.value("type").as_str().unwrap_or(""))?;
    if !finite(e.value("x")) || !finite(e.value("y")) {
        return None;
    }
    if e.contains_key("angle") && !e.value("angle").is_null() && !finite(e.value("angle")) {
        return None;
    }
    let mut s = Element {
        r#type: t,
        id: e.value("id").to_qstring(),
        ..Element::default()
    };
    let x = e.value("x").to_double();
    let y = e.value("y").to_double();
    let mut w = number(e, "width", 0.0);
    let mut h = number(e, "height", 0.0);
    let (mut left, mut top) = (x, y);
    if w < 0.0 {
        left += w;
        w = -w;
    }
    if h < 0.0 {
        top += h;
        h = -h;
    }
    if !in_reach(left) || !in_reach(top) || !in_reach(left + w) || !in_reach(top + h) {
        return None;
    }
    s.r#box = Rect::new(left, top, w, h);
    s.angle = number(e, "angle", 0.0);
    s.color = string_or(e, "strokeColor", "#1e1e1e");
    s.fill = string_or(e, "backgroundColor", "transparent");
    s.fill_style = fill_style_from(e.value("fillStyle").as_str().unwrap_or(""));
    s.width = qclamp(number(e, "strokeWidth", 1.0), 0.05, 200.0);
    s.stroke_style = stroke_style_from(e.value("strokeStyle").as_str().unwrap_or(""));
    s.roughness = qclamp(number(e, "roughness", 1.0), 0.0, 10.0) as i32;
    s.opacity = qclamp(number(e, "opacity", 100.0), 0.0, 100.0) as i32;
    if let Some(r) = e.value("roundness").as_object() {
        s.roundness = r.value("type").to_int_or(3).clamp(1, 3);
    }
    s.locked = e.value("locked").to_bool();
    s.group_ids = string_list(e.value("groupIds"));
    for b in e.value("boundElements").items() {
        let id = b.get("id").to_qstring();
        if !id.is_empty() {
            s.bound_ids.push(id);
        }
    }
    match s.r#type {
        ElementType::Freedraw => {
            let points = e.value("points").items();
            if points.is_empty() {
                return None;
            }
            s.simulate_pressure = e.value("simulatePressure").to_bool_or(true);
            let pressures = e.value("pressures").items();
            let real_pressure = !s.simulate_pressure && pressures.len() == points.len();
            s.points = points_from(points, x, y, pressures, real_pressure)?;
            if !real_pressure {
                s.simulate_pressure = true;
            }
            s.tool = if e.value("customData").get("brulionTool").as_str() == Some("highlighter") {
                Tool::Highlighter
            } else {
                Tool::Pen
            };
        }
        ElementType::Line | ElementType::Arrow => {
            let points = points_from(e.value("points").items(), x, y, &[], false)?;
            if points.len() < 2 {
                return None;
            }
            s.points = points;
            s.start_arrowhead = arrowhead_from(e.value("startArrowhead"));
            s.end_arrowhead = arrowhead_from(e.value("endArrowhead"));
            s.start_bound = e.value("startBinding").get("elementId").to_qstring();
            s.end_bound = e.value("endBinding").get("elementId").to_qstring();
            s.elbowed = e.value("elbowed").to_bool();
            s.polygon = e.value("polygon").to_bool();
        }
        ElementType::Text => {
            let text = e.value("text").as_str()?;
            s.text = text.to_owned();
            s.original_text = string_or(e, "originalText", text);
            s.font_size = qclamp(number(e, "fontSize", 20.0), 1.0, 1000.0);
            s.font_family = qclamp(number(e, "fontFamily", 5.0), 0.0, 1000.0) as i32;
            let lh = number(e, "lineHeight", 1.25);
            s.line_height = if (0.5..=5.0).contains(&lh) { lh } else { 1.25 };
            s.text_align = text_align_from(e.value("textAlign").as_str().unwrap_or(""));
            s.vertical_align = vertical_align_from(e.value("verticalAlign").as_str().unwrap_or(""));
            s.container_id = e.value("containerId").to_qstring();
            s.auto_resize = e.value("autoResize").to_bool_or(true);
        }
        ElementType::Image => {
            s.file_id = e.value("fileId").to_qstring();
            let scale = e.value("scale").items();
            s.flip_x = scale.len() == 2 && scale[0].to_double_or(1.0) < 0.0;
            s.flip_y = scale.len() == 2 && scale[1].to_double_or(1.0) < 0.0;
        }
        ElementType::Rectangle | ElementType::Ellipse | ElementType::Diamond => {}
    }
    s.seed = e.value("seed").to_int_or(1);
    s.version = e.value("version").to_int_or(1);
    s.version_nonce = e.value("versionNonce").to_int();
    s.updated = qclamp(number(e, "updated", 0.0), -1e18, 1e18) as i64;
    s.element = e.clone();
    Some(s)
}

/// The scene name of a fill style.
pub fn fill_style_name(style: FillStyle) -> &'static str {
    match style {
        FillStyle::Hachure => "hachure",
        FillStyle::CrossHatch => "cross-hatch",
        FillStyle::Zigzag => "zigzag",
        FillStyle::Solid => "solid",
    }
}

/// The scene name of a stroke style.
pub fn stroke_style_name(style: StrokeStyle) -> &'static str {
    match style {
        StrokeStyle::Dashed => "dashed",
        StrokeStyle::Dotted => "dotted",
        StrokeStyle::Solid => "solid",
    }
}

/// The scene name of an arrowhead ("" for None; Other as "arrow").
pub fn arrowhead_name(head: Arrowhead) -> &'static str {
    match head {
        Arrowhead::Arrow | Arrowhead::Other => "arrow",
        Arrowhead::Triangle => "triangle",
        Arrowhead::TriangleOutline => "triangle_outline",
        Arrowhead::Bar => "bar",
        Arrowhead::Dot => "dot",
        Arrowhead::Circle => "circle",
        Arrowhead::CircleOutline => "circle_outline",
        Arrowhead::Diamond => "diamond",
        Arrowhead::DiamondOutline => "diamond_outline",
        Arrowhead::None => "",
    }
}

pub fn text_align_name(align: TextAlign) -> &'static str {
    match align {
        TextAlign::Center => "center",
        TextAlign::Right => "right",
        TextAlign::Left => "left",
    }
}

pub fn vertical_align_name(align: VerticalAlign) -> &'static str {
    match align {
        VerticalAlign::Middle => "middle",
        VerticalAlign::Bottom => "bottom",
        VerticalAlign::Top => "top",
    }
}

/// A new stroke as an Excalidraw `freedraw` element (`stroke.element` is ignored).
pub fn stroke_element(stroke: &Element) -> Object {
    let mut e = Object::new();
    e.insert("id", stroke.id.as_str());
    e.insert("type", "freedraw");
    e.insert("angle", 0);
    e.insert("strokeColor", stroke.color.as_str());
    e.insert("backgroundColor", "transparent");
    e.insert("fillStyle", "solid");
    e.insert("strokeWidth", qt_double(stroke.width));
    e.insert("strokeStyle", "solid");
    e.insert("roughness", 0);
    e.insert("opacity", stroke.opacity);
    e.insert("groupIds", Value::Array(Vec::new()));
    e.insert("frameId", Value::Null);
    e.insert("roundness", Value::Null);
    e.insert("seed", stroke.seed);
    e.insert("version", stroke.version);
    e.insert("versionNonce", stroke.version_nonce);
    e.insert("isDeleted", false);
    e.insert("boundElements", Value::Null);
    e.insert("updated", qt_double(stroke.updated as f64));
    e.insert("link", Value::Null);
    e.insert("locked", false);
    e.insert("pressures", pressures_json(stroke));
    e.insert("simulatePressure", stroke.simulate_pressure);
    let points = write_points(&mut e, &stroke.points);
    e.insert(
        "lastCommittedPoint",
        points.last().cloned().unwrap_or(Value::Null),
    );
    if stroke.tool == Tool::Highlighter {
        let mut custom = Object::new();
        custom.insert("brulionTool", "highlighter");
        e.insert("customData", custom);
    }
    e
}

/// A binding as written: the one read with its elementId replaced, or a new one.
fn binding_json(read: &Value, id: &str) -> Value {
    if id.is_empty() {
        return Value::Null;
    }
    let mut b = match read.as_object() {
        Some(o) => o.clone(),
        None => {
            let mut o = Object::new();
            o.insert("focus", 0);
            o.insert("gap", 1);
            o
        }
    };
    b.insert("elementId", id);
    Value::Object(b)
}

/// boundElements: `[{id, type}]` — an entry read kept as it was; with `types`, bound elements
/// not in the drawing left out.
fn bound_elements_json(
    ids: &[String],
    read: &[Value],
    types: Option<&HashMap<String, ElementType>>,
) -> Value {
    let mut bound = Vec::new();
    for id in ids {
        let mut entry = Object::new();
        for v in read {
            if v.get("id").to_qstring() == *id {
                entry = v.to_object();
            }
        }
        if let Some(types) = types {
            let Some(t) = types.get(id) else { continue };
            entry.insert(
                "type",
                if *t == ElementType::Text {
                    "text"
                } else {
                    "arrow"
                },
            );
        } else if !entry.contains_key("type") {
            entry.insert("type", "arrow");
        }
        entry.insert("id", id.as_str());
        bound.push(Value::Object(entry));
    }
    if bound.is_empty() {
        Value::Null
    } else {
        Value::Array(bound)
    }
}

/// What an element made in Brulion starts from: Excalidraw's template of its kind.
fn new_element(s: &Element) -> Object {
    if s.r#type == ElementType::Freedraw {
        return stroke_element(s);
    }
    let mut e = Object::new();
    e.insert("frameId", Value::Null);
    e.insert("link", Value::Null);
    if is_linear(s.r#type) {
        e.insert("lastCommittedPoint", Value::Null);
        e.insert(
            if s.r#type == ElementType::Arrow {
                "elbowed"
            } else {
                "polygon"
            },
            false,
        );
    } else if s.r#type == ElementType::Image {
        e.insert("status", "saved");
        e.insert(
            "scale",
            Value::Array(vec![Value::Integer(1), Value::Integer(1)]),
        );
    }
    e
}

/// The element as the scene stores it: `e.element` itself while its version and id are the ones
/// read; else `e.element` (or Excalidraw's template of its kind) with every field Brulion models
/// written over. `types` (id → kind) names the kinds of the elements in boundElements.
pub fn element_json(s: &Element, types: Option<&HashMap<String, ElementType>>) -> Object {
    if as_read(s) {
        s.element.clone()
    } else {
        rewritten_element(s, types)
    }
}

/// Not changed since it was read.
pub(crate) fn as_read(s: &Element) -> bool {
    !s.element.is_empty()
        && s.version == s.element.value("version").to_int_or(1)
        && s.id == s.element.value("id").to_qstring()
}

fn rewritten_element(s: &Element, types: Option<&HashMap<String, ElementType>>) -> Object {
    let mut e = if s.element.is_empty() {
        new_element(s)
    } else {
        s.element.clone()
    };
    e.insert("id", s.id.as_str());
    e.insert("type", element_type_name(s.r#type));
    e.insert("angle", qt_double(s.angle));
    e.insert("strokeColor", s.color.as_str());
    e.insert("backgroundColor", s.fill.as_str());
    e.insert("fillStyle", fill_style_name(s.fill_style));
    e.insert("strokeWidth", qt_double(s.width));
    e.insert("strokeStyle", stroke_style_name(s.stroke_style));
    e.insert("roughness", s.roughness);
    e.insert("opacity", s.opacity);
    if s.roundness == 0 {
        e.insert("roundness", Value::Null);
    } else if e.value("roundness").get("type").to_int() != s.roundness {
        let mut r = Object::new();
        r.insert("type", s.roundness);
        e.insert("roundness", r);
    }
    e.insert("locked", s.locked);
    e.insert(
        "groupIds",
        Value::Array(
            s.group_ids
                .iter()
                .map(|g| Value::from(g.as_str()))
                .collect(),
        ),
    );
    let bound = bound_elements_json(&s.bound_ids, e.value("boundElements").items(), types);
    e.insert("boundElements", bound);
    e.insert("seed", s.seed);
    e.insert("version", s.version);
    e.insert("versionNonce", s.version_nonce);
    e.insert("isDeleted", false);
    e.insert("updated", qt_double(s.updated as f64));
    if has_points(s.r#type) {
        let points = write_points(&mut e, &s.points);
        if s.r#type == ElementType::Freedraw {
            e.insert("pressures", pressures_json(s));
            e.insert("simulatePressure", s.simulate_pressure);
            if e.contains_key("lastCommittedPoint") {
                e.insert(
                    "lastCommittedPoint",
                    points.last().cloned().unwrap_or(Value::Null),
                );
            }
            let mut custom = e.value("customData").to_object();
            if s.tool == Tool::Highlighter {
                custom.insert("brulionTool", "highlighter");
            } else {
                custom.remove("brulionTool");
            }
            if custom.is_empty() {
                e.remove("customData");
            } else {
                e.insert("customData", custom);
            }
        } else {
            if s.start_arrowhead != Arrowhead::Other {
                e.insert(
                    "startArrowhead",
                    string_or_null(arrowhead_name(s.start_arrowhead)),
                );
            }
            if s.end_arrowhead != Arrowhead::Other {
                e.insert(
                    "endArrowhead",
                    string_or_null(arrowhead_name(s.end_arrowhead)),
                );
            }
            let start = binding_json(e.value("startBinding"), &s.start_bound);
            e.insert("startBinding", start);
            let end = binding_json(e.value("endBinding"), &s.end_bound);
            e.insert("endBinding", end);
            if s.r#type == ElementType::Arrow {
                e.insert("elbowed", s.elbowed);
            } else if s.polygon || e.contains_key("polygon") {
                e.insert("polygon", s.polygon);
            }
        }
    } else {
        e.insert("x", qt_double(round2(s.r#box.x)));
        e.insert("y", qt_double(round2(s.r#box.y)));
        e.insert("width", qt_double(round2(s.r#box.w)));
        e.insert("height", qt_double(round2(s.r#box.h)));
    }
    if s.r#type == ElementType::Text {
        e.insert("text", s.text.as_str());
        e.insert("originalText", s.original_text.as_str());
        e.insert("fontSize", qt_double(s.font_size));
        e.insert("fontFamily", s.font_family);
        e.insert("textAlign", text_align_name(s.text_align));
        e.insert("verticalAlign", vertical_align_name(s.vertical_align));
        e.insert("lineHeight", qt_double(s.line_height));
        e.insert("containerId", string_or_null(&s.container_id));
        e.insert("autoResize", s.auto_resize);
    } else if s.r#type == ElementType::Image {
        e.insert("fileId", string_or_null(&s.file_id));
        e.insert(
            "scale",
            Value::Array(vec![
                Value::Integer(if s.flip_x { -1 } else { 1 }),
                Value::Integer(if s.flip_y { -1 } else { 1 }),
            ]),
        );
    }
    e
}

/// The marker of a polygon's label in its customData.
const LABEL_MARKER: &str = "brulionLabel";

fn has_label_marker(element: &Object) -> bool {
    element.value("customData").get(LABEL_MARKER).to_bool()
}

/// `group` first in the element's groupIds (in place of the innermost one when `replace_first`).
fn put_group_first(e: &mut Object, group: &str, replace_first: bool) {
    let mut groups = e.value("groupIds").to_array();
    if groups.first().is_some_and(|g| g.to_qstring() == group) {
        return;
    }
    if replace_first && !groups.is_empty() {
        groups.remove(0);
    }
    groups.insert(0, Value::from(group));
    e.insert("groupIds", Value::Array(groups));
}

/// The labels of polygons as Brulion keeps them (see `polygon_label_group`).
fn attach_polygon_labels(d: &mut Drawing) {
    let mut members: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, s) in d.strokes.iter().enumerate() {
        if let Some(g) = s.group_ids.first() {
            members.entry(g.clone()).or_default().push(i);
        }
    }
    if members.is_empty() {
        return;
    }
    let mut foreign_groups: HashSet<String> = HashSet::new();
    for v in &d.foreign {
        for g in v.get("groupIds").items() {
            foreign_groups.insert(g.to_qstring());
        }
    }
    let mut labelled: HashSet<String> = HashSet::new();
    for e in &d.strokes {
        if e.r#type == ElementType::Text && !e.container_id.is_empty() {
            labelled.insert(e.container_id.clone());
        }
    }
    for i in 0..d.strokes.len() {
        let t = &d.strokes[i];
        if t.r#type != ElementType::Text
            || t.id.is_empty()
            || !t.container_id.is_empty()
            || t.group_ids.is_empty()
            || !has_label_marker(&t.element)
        {
            continue;
        }
        let group = t.group_ids[0].clone();
        let Some(inside) = members.get(&group) else {
            continue;
        };
        if inside.len() != 2 || foreign_groups.contains(&group) {
            continue;
        }
        let j = if inside[0] == i { inside[1] } else { inside[0] };
        let p = &d.strokes[j];
        if p.id.is_empty()
            || !is_linear(p.r#type)
            || !holds_label(p)
            || labelled.contains(&p.id)
            || p.group_ids.is_empty()
            || p.group_ids[0] != group
            || p.group_ids[1..] != t.group_ids[1..]
        {
            continue;
        }
        labelled.insert(p.id.clone());
        let polygon_id = p.id.clone();
        let label_id = t.id.clone();
        let written = polygon_label_group(&polygon_id);
        {
            let label = &mut d.strokes[i];
            label.container_id = polygon_id.clone();
            label.group_ids.remove(0);
            if group != written {
                put_group_first(&mut label.element, &written, true);
            }
        }
        let polygon = &mut d.strokes[j];
        polygon.group_ids.remove(0);
        if !polygon.bound_ids.contains(&label_id) {
            polygon.bound_ids.push(label_id);
        }
        if group != written {
            put_group_first(&mut polygon.element, &written, true);
        }
    }
}

/// The labels of polygons as the scene stores them: `written[i]` is `strokes[i]`'s JSON.
fn detach_polygon_labels(strokes: &[Element], written: &mut [Object]) {
    let mut by_id: HashMap<&str, &Element> = HashMap::new();
    for s in strokes {
        if !s.id.is_empty() {
            by_id.entry(s.id.as_str()).or_insert(s);
        }
    }
    let mut label_of: HashMap<String, String> = HashMap::new();
    for s in strokes {
        if s.r#type != ElementType::Text || s.container_id.is_empty() {
            continue;
        }
        if let Some(c) = by_id.get(s.container_id.as_str())
            && is_linear(c.r#type)
            && holds_label(c)
            && !label_of.contains_key(&c.id)
        {
            label_of.insert(c.id.clone(), s.id.clone());
        }
    }
    for (s, e) in strokes.iter().zip(written.iter_mut()) {
        let label = s.r#type == ElementType::Text
            && label_of
                .get(&s.container_id)
                .map(String::as_str)
                .unwrap_or("")
                == s.id
            && !s.id.is_empty();
        if label {
            e.insert("containerId", Value::Null);
            let mut custom = e.value("customData").to_object();
            if !custom.value(LABEL_MARKER).to_bool() {
                custom.insert(LABEL_MARKER, true);
                e.insert("customData", custom);
            }
            put_group_first(e, &polygon_label_group(&s.container_id), false);
        } else if let Some(text) = label_of.get(&s.id) {
            put_group_first(e, &polygon_label_group(&s.id), false);
            let mut bound = e.value("boundElements").to_array();
            let before = bound.len();
            bound.retain(|b| b.get("id").to_qstring() != *text);
            if bound.len() != before {
                e.insert(
                    "boundElements",
                    if bound.is_empty() {
                        Value::Null
                    } else {
                        Value::Array(bound)
                    },
                );
            }
        } else if s.r#type == ElementType::Text
            && has_label_marker(e)
            && (s.element.is_empty() || s.element.value("version").to_int_or(1) != s.version)
        {
            let mut custom = e.value("customData").to_object();
            custom.remove(LABEL_MARKER);
            if custom.is_empty() {
                e.remove("customData");
            } else {
                e.insert("customData", custom);
            }
        }
    }
}

/// The innermost group a polygon's label shares with the polygon in a scene
/// (docs/SYNTAX.md §2 "Labels in polygons").
pub fn polygon_label_group(polygon_id: &str) -> String {
    format!("brulion-label-{polygon_id}")
}

/// The scene's root object (`type` "excalidraw", `elements` an array when present), within
/// [`MAX_SCENE_BYTES`] and [`MAX_SCENE_CONTAINERS`].
pub fn scene_root(json: &[u8]) -> Option<Object> {
    if json.len() > MAX_SCENE_BYTES || containers(json) > MAX_SCENE_CONTAINERS {
        return None;
    }
    let doc = parse(json).ok()?;
    let root = doc.as_object()?;
    is_scene(root).then(|| root.clone())
}

/// The drawing in a scene's root object (deleted elements dropped).
pub fn scene_from_object(root: &Object) -> Option<Drawing> {
    if !is_scene(root) {
        return None;
    }
    let mut d = Drawing::default();
    for v in root.value("elements").items() {
        let e = v.to_object();
        if e.value("isDeleted").to_bool() {
            continue;
        }
        match element_from_json(&e) {
            Some(s) => d.strokes.push(s),
            None => d.foreign.push(v.clone()),
        }
    }
    attach_polygon_labels(&mut d);
    d.app_state = root.value("appState").to_object();
    d.files = root.value("files").to_object();
    let paper = d.app_state.value("viewBackgroundColor").to_qstring();
    if !paper.is_empty() {
        d.paper = paper;
    }
    d.background = background_from_name(
        d.app_state
            .value("brulionBackground")
            .as_str()
            .unwrap_or(""),
    );
    d.theme = paper_theme_from_name(d.app_state.value("brulionTheme").as_str().unwrap_or(""));
    d.scene = root.clone();
    for key in ["type", "version", "elements", "appState", "files"] {
        d.scene.remove(key);
    }
    Some(d)
}

/// The drawing in a scene's JSON (UTF-8).
pub fn parse_scene(json: &[u8]) -> Option<Drawing> {
    scene_from_object(&scene_root(json)?)
}

/// `strokes` as the scene stores them; those `rewrite` names with every field Brulion models
/// written over, the others as they were read.
pub(crate) fn written_elements(strokes: &[Element], rewrite: &[bool]) -> Vec<Object> {
    let mut types: HashMap<String, ElementType> = HashMap::with_capacity(strokes.len());
    for s in strokes {
        types.insert(s.id.clone(), s.r#type);
    }
    let mut written: Vec<Object> = strokes
        .iter()
        .zip(rewrite)
        .map(|(s, &rewrite)| {
            if rewrite {
                rewritten_element(s, Some(&types))
            } else {
                s.element.clone()
            }
        })
        .collect();
    detach_polygon_labels(strokes, &mut written);
    written
}

/// The scene's `appState`.
pub(crate) fn app_state_json(drawing: &Drawing) -> Object {
    let mut app_state = drawing.app_state.clone();
    app_state.insert("viewBackgroundColor", drawing.paper.as_str());
    if drawing.background == Background::Plain {
        app_state.remove("brulionBackground");
    } else {
        app_state.insert("brulionBackground", background_name(drawing.background));
    }
    if drawing.theme == PaperTheme::Auto {
        app_state.remove("brulionTheme");
    } else {
        app_state.insert("brulionTheme", paper_theme_name(drawing.theme));
    }
    app_state
}

/// Excalidraw's fractional indices `list` rise.
pub(crate) fn indices_rise<'a>(list: impl Iterator<Item = &'a str>) -> bool {
    let list: Vec<&str> = list.collect();
    list.windows(2)
        .all(|w| utf16_cmp(w[0], w[1]) == std::cmp::Ordering::Less)
}

/// The scene [`scene_json`] writes, as an object.
pub fn scene_object(drawing: &Drawing) -> Object {
    let mut root = drawing.scene.clone();
    root.insert("type", "excalidraw");
    root.insert("version", 2);
    if !root.value("source").is_string() {
        root.insert("source", SCENE_SOURCE);
    }
    let changed: Vec<bool> = drawing.strokes.iter().map(|s| !as_read(s)).collect();
    let mut written = written_elements(&drawing.strokes, &changed);
    for v in &drawing.foreign {
        written.push(v.to_object());
    }
    let rising = indices_rise(written.iter().filter_map(|e| e.value("index").as_str()));
    let mut elements = Vec::with_capacity(written.len());
    let mut file_ids: HashSet<String> = HashSet::new();
    let n = drawing.strokes.len();
    for (i, mut e) in written.into_iter().enumerate() {
        if !rising {
            e.remove("index");
        }
        if e.value("type").as_str() == Some("image") {
            file_ids.insert(e.value("fileId").to_qstring());
        }
        if i >= n && !drawing.foreign[i - n].is_object() {
            elements.push(drawing.foreign[i - n].clone());
        } else {
            elements.push(Value::Object(e));
        }
    }
    root.insert("elements", Value::Array(elements));
    root.insert("appState", app_state_json(drawing));
    let mut files = Object::new();
    for (key, value) in drawing.files.iter() {
        if file_ids.contains(key.as_str()) {
            files.insert(key.clone(), value.clone());
        }
    }
    root.insert("files", files);
    root
}

/// The scene's JSON (UTF-8, compact), as `QJsonDocument` writes it.
pub fn scene_json(drawing: &Drawing) -> Vec<u8> {
    to_json(&Value::Object(scene_object(drawing)), JsonFormat::Compact).into_bytes()
}

/// The SVG payload of a scene: the base64 between the payload markers (version 2, compressed).
pub fn encode_payload(scene_json: &[u8]) -> Vec<u8> {
    let mut wrapper: Vec<u8> =
        br#"{"version":"1","encoding":"bstring","compressed":true,"encoded":"#.to_vec();
    append_byte_string_json(&mut wrapper, &deflate(scene_json));
    wrapper.push(b'}');
    crate::base64::encode(&wrapper).into_bytes()
}

/// The scene JSON in a payload's base64 of `version` (1 or 2).
pub fn decode_payload(base64: &[u8], version: i32) -> Option<Vec<u8>> {
    let mut b64 = Vec::with_capacity(base64.len().min(MAX_SCENE_BYTES + 1));
    for &c in base64 {
        if matches!(c, b' ' | b'\n' | b'\r' | b'\t') {
            continue;
        }
        if b64.len() == MAX_SCENE_BYTES {
            return None;
        }
        b64.push(c);
    }
    if b64.is_empty() {
        return None;
    }
    let decoded = crate::base64::decode_strict(&b64)?;
    let json = if version >= 2 {
        decoded
            .iter()
            .map(|&b| char::from(b))
            .collect::<String>()
            .into_bytes()
    } else {
        decoded
    };
    unwrap_payload(json)
}

/// The scene JSON embedded in an SVG; `Err(NoScene)` when there is none, `Err(Corrupt)` when it
/// cannot be read.
pub fn svg_payload(svg: &[u8]) -> Result<Vec<u8>, ReadError> {
    let Some(t) = find(svg, PAYLOAD_TYPE, 0) else {
        return Err(ReadError::NoScene);
    };
    let start = find(svg, PAYLOAD_START, t).ok_or(ReadError::Corrupt)?;
    let from = start + PAYLOAD_START.len();
    let end = find(svg, PAYLOAD_END, from).ok_or(ReadError::Corrupt)?;
    let mut version = 1;
    if let Some(v) = find(svg, PAYLOAD_VERSION, 0)
        && v < start
    {
        let mut i = v + PAYLOAD_VERSION.len();
        let mut n = 0;
        let mut digits = false;
        while i < svg.len() && svg[i].is_ascii_digit() && n < 1000 {
            n = n * 10 + i32::from(svg[i] - b'0');
            digits = true;
            i += 1;
        }
        if digits {
            version = n;
        }
    }
    decode_payload(&svg[from..end], version).ok_or(ReadError::Corrupt)
}

/// The start of a file is an SVG with an embedded Excalidraw scene (the payload type is there).
pub fn looks_like_excalidraw_svg(head: &[u8]) -> bool {
    find(head, PAYLOAD_TYPE, 0).is_some()
}

/// zlib (RFC 1950) compression as miniz's `mz_compress2` at its default level (6) writes it.
pub fn deflate(data: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
    if encoder.write_all(data).is_err() {
        return Vec::new();
    }
    let out = encoder.finish().unwrap_or_default();
    // miniz sends a block that did not shrink (the whole bytes of it written + 1 ≥ the input) as a
    // raw block; miniz_oxide skips that check for inputs of 32 bytes or less.
    if data.is_empty() || data.len() > 32 || out.len() < 6 {
        return out;
    }
    let Some(bits) = static_block_bits(&out[2..out.len() - 4]) else {
        return out;
    };
    if bits / 8 + 1 < data.len() {
        return out;
    }
    let n = data.len() as u16;
    let mut raw = out[..2].to_vec();
    raw.push(0x01); // the final block, raw
    raw.extend_from_slice(&n.to_le_bytes());
    raw.extend_from_slice(&(!n).to_le_bytes());
    raw.extend_from_slice(data);
    raw.extend_from_slice(&out[out.len() - 4..]); // the Adler-32 of the same bytes
    raw
}

/// The bits of a deflate stream's first block, when it is a final block of the static Huffman codes
/// (what miniz writes for fewer than 48 bytes): its header up to its end-of-block code.
fn static_block_bits(stream: &[u8]) -> Option<usize> {
    let mut pos = 0usize;
    let mut bit = || -> Option<u32> {
        let b = (stream.get(pos / 8)? >> (pos % 8)) & 1;
        pos += 1;
        Some(u32::from(b))
    };
    let bits_lsb = |n: u32, bit: &mut dyn FnMut() -> Option<u32>| -> Option<u32> {
        let mut v = 0;
        for k in 0..n {
            v |= bit()? << k;
        }
        Some(v)
    };
    if bits_lsb(3, &mut bit)? != 0b011 {
        return None; // not BFINAL with BTYPE 01
    }
    loop {
        // A literal/length code, most significant bit first.
        let mut code = 0;
        for _ in 0..7 {
            code = (code << 1) | bit()?;
        }
        let symbol = if code <= 0b0010111 {
            256 + code
        } else {
            code = (code << 1) | bit()?;
            match code {
                0b0011_0000..=0b1011_1111 => code - 0b0011_0000,
                0b1100_0000..=0b1100_0111 => 280 + code - 0b1100_0000,
                _ => {
                    code = (code << 1) | bit()?;
                    144 + code.checked_sub(0b1_1001_0000)?
                }
            }
        };
        match symbol {
            0..=255 => {}
            256 => break,
            257..=285 => {
                let extra = match symbol {
                    265..=284 => (symbol - 261) / 4,
                    _ => 0,
                };
                bits_lsb(extra, &mut bit)?;
                let mut distance = 0;
                for _ in 0..5 {
                    distance = (distance << 1) | bit()?;
                }
                if distance >= 4 {
                    bits_lsb((distance - 2) / 2, &mut bit)?;
                }
            }
            _ => return None,
        }
    }
    Some(pos)
}

/// zlib decompression: `None` for a broken stream or more than `limit` bytes.
pub fn inflate(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    if data.is_empty() {
        return None;
    }
    let input = &data[..data.len().min(MAX_SCENE_BYTES)];
    let mut stream = flate2::Decompress::new(true);
    let mut out: Vec<u8> = Vec::new();
    const CHUNK: usize = 64 * 1024;
    loop {
        let before_out = out.len();
        let before_in = stream.total_in() as usize;
        out.reserve(CHUNK);
        let status = stream
            .decompress_vec(&input[before_in..], &mut out, flate2::FlushDecompress::None)
            .ok()?;
        if status == flate2::Status::StreamEnd {
            break;
        }
        if out.len() > limit {
            return None;
        }
        if out.len() == before_out && stream.total_in() as usize == before_in {
            return None; // truncated (no progress without more input)
        }
    }
    (out.len() <= limit).then_some(out)
}
