//! Copying elements between drawings — and between Brulion and excalidraw.com — through the
//! system clipboard (`drawing/clipboard.h`): Excalidraw's clipboard JSON
//! `{"type":"excalidraw/clipboard","elements":[…],"files":{…}}`, written and read both ways.

use std::collections::HashSet;

use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};

use crate::edit::{EditStamp, duplicate_elements, is_locked, move_elements};
use crate::excalidraw::{
    MAX_SCENE_BYTES, MAX_SCENE_CONTAINERS, containers, scene_from_object, scene_object,
};
use crate::geom::{Point, Rect};
use crate::geometry::element_bounds;
use crate::model::*;
use crate::qjson::to_object;

/// The `type` of Excalidraw's clipboard.
pub const CLIPBOARD_TYPE: &str = "excalidraw/clipboard";
/// The most elements one paste takes.
pub const MAX_PASTED_ELEMENTS: usize = 20_000;

/// The elements `ids` of `d` as Excalidraw's clipboard JSON (compact, UTF-8); empty when nothing
/// is copied.
pub fn clipboard_json(d: &Drawing, ids: &[String]) -> Vec<u8> {
    let want: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let mut taken: HashSet<String> = HashSet::new();
    for e in &d.strokes {
        if !e.id.is_empty() && want.contains(e.id.as_str()) && !is_locked(d, e) {
            taken.insert(e.id.clone());
        }
    }
    if taken.is_empty() {
        return Vec::new();
    }
    let mut out = Drawing {
        files: d.files.clone(),
        ..Drawing::default()
    };
    let mut written: HashSet<String> = HashSet::new();
    for original in &d.strokes {
        if !taken.contains(&original.id) || written.contains(&original.id) {
            continue;
        }
        written.insert(original.id.clone());
        let mut e = original.clone();
        let before = e.bound_ids.len();
        e.bound_ids.retain(|b| taken.contains(b));
        let mut cut = e.bound_ids.len() != before;
        for r in [&mut e.start_bound, &mut e.end_bound, &mut e.container_id] {
            if !r.is_empty() && !taken.contains(r.as_str()) {
                r.clear();
                cut = true;
            }
        }
        if cut {
            e.version = if e.version < i32::MAX {
                e.version + 1
            } else {
                2
            };
        }
        out.strokes.push(e);
    }
    let scene = scene_object(&out);
    let mut clip = Object::new();
    clip.insert("type", CLIPBOARD_TYPE);
    clip.insert("elements", scene.value("elements").clone());
    clip.insert("files", scene.value("files").clone());
    to_json(&Value::Object(clip), JsonFormat::Compact).into_bytes()
}

/// What a clipboard's text holds for a drawing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClipboardContent {
    /// The elements Brulion draws, in their order, with the ids they had there.
    pub elements: Vec<Element>,
    /// The pictures they show.
    pub files: Object,
    /// Elements left out (not drawn by Brulion, or beyond [`MAX_PASTED_ELEMENTS`]).
    pub skipped: usize,
}

fn ascii_trimmed(text: &[u8]) -> &[u8] {
    let is_space = |c: &u8| matches!(c, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r');
    let start = text.iter().position(|c| !is_space(c)).unwrap_or(text.len());
    let end = text
        .iter()
        .rposition(|c| !is_space(c))
        .map_or(start, |i| i + 1);
    &text[start..end.max(start)]
}

/// The clipboard's text as elements (`None` for anything but Excalidraw's clipboard or a scene).
pub fn parse_clipboard(text: &[u8]) -> Option<ClipboardContent> {
    if text.len() > MAX_SCENE_BYTES {
        return None;
    }
    let trimmed = ascii_trimmed(text);
    if trimmed.first() != Some(&b'{') || containers(trimmed) > MAX_SCENE_CONTAINERS {
        return None;
    }
    let doc = parse(trimmed).ok()?;
    let root = doc.as_object()?;
    let t = root.value("type").to_qstring();
    if t != CLIPBOARD_TYPE && t != "excalidraw-api/clipboard" && t != "excalidraw" {
        return None;
    }
    let given = root.value("elements").as_array()?;
    let mut out = ClipboardContent::default();
    let mut elements = Vec::new();
    for v in given {
        if v.is_object() && v.get("isDeleted").to_bool() {
            continue;
        }
        if !v.is_object() || elements.len() >= MAX_PASTED_ELEMENTS {
            out.skipped += 1;
        } else {
            elements.push(v.clone());
        }
    }
    let mut scene = Object::new();
    scene.insert("type", "excalidraw");
    scene.insert("elements", Value::Array(elements));
    scene.insert("files", to_object(root.value("files")));
    let d = scene_from_object(&scene)?;
    out.elements = d.strokes;
    out.files = d.files;
    out.skipped += d.foreign.len();
    Some(out)
}

/// Add the pasted elements on top of `d`, as Excalidraw pastes them (see the C++ header). The
/// new elements' ids, in drawing order.
pub fn paste_elements(
    d: &mut Drawing,
    content: &ClipboardContent,
    at: Point,
    s: &EditStamp,
) -> Vec<String> {
    if content.elements.is_empty() || !at.x.is_finite() || !at.y.is_finite() {
        return Vec::new();
    }
    let mut tmp = Drawing {
        strokes: content.elements.clone(),
        ..Drawing::default()
    };
    let mut all = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (i, e) in tmp.strokes.iter_mut().enumerate() {
        e.locked = false;
        if e.id.is_empty() || seen.contains(&e.id) {
            e.id = format!("\u{1f}paste{i}");
            while seen.contains(&e.id) {
                e.id.push('\u{1f}');
            }
        }
        seen.insert(e.id.clone());
        all.push(e.id.clone());
    }
    let copies = duplicate_elements(&mut tmp, &all, Point::new(0.0, 0.0), s);
    if copies.is_empty() {
        return Vec::new();
    }
    let copied: HashSet<String> = copies.iter().cloned().collect();
    let mut r#box = Rect::default();
    for e in &tmp.strokes {
        if copied.contains(&e.id) {
            r#box.unite(&element_bounds(e));
        }
    }
    if !r#box.is_null() {
        let delta = at - r#box.center();
        move_elements(
            &mut tmp,
            &copied,
            Point::new(
                (delta.x * 100.0).round() / 100.0,
                (delta.y * 100.0).round() / 100.0,
            ),
            s,
        );
    }
    let mut pasted = Vec::new();
    for mut e in tmp.strokes {
        if !copied.contains(&e.id) {
            continue;
        }
        if e.element.contains_key("frameId") {
            e.element.insert("frameId", Value::Null);
        }
        if !e.file_id.is_empty()
            && !d.files.contains_key(&e.file_id)
            && content.files.contains_key(&e.file_id)
        {
            d.files
                .insert(e.file_id.as_str(), content.files.value(&e.file_id).clone());
        }
        pasted.push(e);
    }
    d.strokes.extend(pasted);
    copies
}
