//! One API for the files a drawing lives in (`drawing/drawingfile.h`): Brulion's SVG with the
//! scene embedded, a `.excalidraw` JSON file and an Obsidian Excalidraw plugin file — each read
//! and written back in its own format.

use std::sync::Arc;

use brulion_qtjson::{Object, Value};

use crate::excalidraw::{
    MAX_SCENE_BYTES, MAX_SCENE_CONTAINERS, containers, encode_payload, looks_like_excalidraw_svg,
    parse_scene, scene_json, scene_object, svg_payload,
};
use crate::excalidrawmd::{
    Encoding, ExcalidrawMarkdown, keep_excalidraw_markdown, looks_like_excalidraw_json,
    looks_like_excalidraw_markdown, new_excalidraw_markdown, read_excalidraw_markdown,
    stringify_json, with_code_block, write_excalidraw_markdown,
};
use crate::geom::Rect;
use crate::keep::scene_with;
use crate::model::*;
use crate::svgwrite::{SvgOptions, to_svg};

/// The format a drawing file is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileFormat {
    #[default]
    Svg,
    Excalidraw,
    ExcalidrawMarkdown,
}

/// "svg", "excalidraw", "excalidrawMd".
pub fn format_name(format: FileFormat) -> &'static str {
    match format {
        FileFormat::Excalidraw => "excalidraw",
        FileFormat::ExcalidrawMarkdown => "excalidrawMd",
        FileFormat::Svg => "svg",
    }
}

/// A drawing as read from its file, with what writing it back in that format needs.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawingFile {
    pub format: FileFormat,
    pub drawing: Drawing,
    /// ExcalidrawMarkdown: the file's layout.
    pub markdown: Option<Arc<ExcalidrawMarkdown>>,
    /// false: shown, never written (the plugin's oldest form).
    pub writable: bool,
}

impl Default for DrawingFile {
    /// An SVG file, writable (as the C++'s member initialisers).
    fn default() -> Self {
        DrawingFile {
            format: FileFormat::default(),
            drawing: Drawing::default(),
            markdown: None,
            writable: true,
        }
    }
}

/// A `.excalidraw` file as Excalidraw's serializeAsJSON writes it.
fn excalidraw_file_json(scene: &Object) -> Vec<u8> {
    const FIRST: [&str; 6] = ["type", "version", "source", "elements", "appState", "files"];
    let rank = |key: &str| FIRST.iter().position(|k| *k == key).unwrap_or(FIRST.len());
    let mut keys: Vec<&str> = scene.keys().collect();
    keys.sort_by_key(|k| rank(k));
    if keys.is_empty() {
        return b"{}\n".to_vec();
    }
    let mut out = b"{".to_vec();
    for key in keys {
        out.extend_from_slice(if out.len() == 1 { b"\n  " } else { b",\n  " });
        out.extend_from_slice(&stringify_json(&Value::from(key), b"  "));
        out.extend_from_slice(b": ");
        let value = stringify_json(scene.value(key), b"  ");
        for &b in &value {
            if b == b'\n' {
                out.extend_from_slice(b"\n  ");
            } else {
                out.push(b);
            }
        }
    }
    out.extend_from_slice(b"\n}\n");
    out
}

/// The drawing in a file's bytes (see the C++ header).
pub fn read_drawing_file(bytes: &[u8]) -> Result<DrawingFile, ReadError> {
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if text.starts_with(b"---") {
        let read = read_excalidraw_markdown(bytes)?;
        return Ok(DrawingFile {
            format: FileFormat::ExcalidrawMarkdown,
            drawing: read.drawing,
            writable: read.layout.encoding != Encoding::Legacy,
            markdown: Some(Arc::new(read.layout)),
        });
    }
    let first = text
        .iter()
        .find(|&&c| !matches!(c, b' ' | b'\n' | b'\r' | b'\t'));
    if first == Some(&b'{') {
        let d = parse_scene(text).ok_or(ReadError::NoScene)?;
        return Ok(DrawingFile {
            format: FileFormat::Excalidraw,
            drawing: d,
            markdown: None,
            writable: true,
        });
    }
    let scene = svg_payload(text)?;
    let d = parse_scene(&scene).ok_or(ReadError::Corrupt)?;
    Ok(DrawingFile {
        format: FileFormat::Svg,
        drawing: d,
        markdown: None,
        writable: true,
    })
}

/// The file of `drawing` in `file`'s format; empty when `file` is not writable.
pub fn write_drawing_file(
    file: &DrawingFile,
    drawing: &Drawing,
    now: i64,
    options: &SvgOptions,
) -> Vec<u8> {
    if !file.writable {
        return Vec::new();
    }
    match file.format {
        FileFormat::Excalidraw => excalidraw_file_json(&scene_object(drawing)),
        FileFormat::ExcalidrawMarkdown => match &file.markdown {
            Some(m) => write_excalidraw_markdown(m, drawing, now),
            None => Vec::new(),
        },
        FileFormat::Svg => to_svg(drawing, options),
    }
}

/// `bytes`, read as `file`, with `drawing` in place of the drawing it holds. A `.excalidraw` or a
/// plugin file keeps every byte that did not change, also of what Brulion does not know; an SVG is
/// drawn anew. `None`: a file never written (`writable`).
pub fn write_into_file(
    bytes: &[u8],
    file: &DrawingFile,
    drawing: &Drawing,
    now: i64,
) -> Option<Vec<u8>> {
    match file.format {
        FileFormat::Svg => Some(to_svg(drawing, &SvgOptions::default())),
        FileFormat::ExcalidrawMarkdown => {
            keep_excalidraw_markdown(file.markdown.as_ref()?, &file.drawing, drawing, now)
        }
        FileFormat::Excalidraw => {
            let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
            let kept = scene_with(text, &file.drawing, drawing, None)?;
            Some([&bytes[..bytes.len() - text.len()], &kept.json].concat())
        }
    }
}

/// A copy of the file `bytes`, read as `file`, with `drawing` in place of the drawing it holds: as
/// [`write_into_file`], and one in the plugin's oldest form gets the form of its later versions.
pub fn write_copy(
    bytes: &[u8],
    file: &DrawingFile,
    drawing: &Drawing,
    now: i64,
) -> Option<Vec<u8>> {
    if file.writable {
        return write_into_file(bytes, file, drawing, now);
    }
    let bytes = with_code_block(file.markdown.as_ref()?)?;
    let file = read_drawing_file(&bytes).ok()?;
    write_into_file(&bytes, &file, drawing, now)
}

/// A new file with `drawing`.
pub fn new_drawing_file(format: FileFormat, drawing: &Drawing) -> Vec<u8> {
    match format {
        FileFormat::Svg => to_svg(drawing, &SvgOptions::default()),
        FileFormat::Excalidraw => excalidraw_file_json(&scene_object(drawing)),
        FileFormat::ExcalidrawMarkdown => new_excalidraw_markdown(drawing),
    }
}

/// `drawing` written as `file` reads back: no limit of the readers is crossed.
pub fn reads_back(file: &DrawingFile, drawing: &Drawing, now: i64) -> bool {
    if !file.writable {
        return false;
    }
    let json = scene_json(drawing);
    let around = file.markdown.as_ref().map_or(0, |m| m.bytes.len());
    if json.len() + around <= MAX_SCENE_BYTES / 8 {
        return true;
    }
    if file.format != FileFormat::Svg {
        return read_drawing_file(&write_drawing_file(
            file,
            drawing,
            now,
            &SvgOptions::default(),
        ))
        .is_ok();
    }
    if json.len() > MAX_SCENE_BYTES || containers(&json) > MAX_SCENE_CONTAINERS {
        return false;
    }
    encode_payload(&json).len() <= MAX_SCENE_BYTES
}

/// `path.endsWith(suffix, Qt::CaseInsensitive)` of an ASCII suffix: the last characters equal
/// after case folding ("ſ" folds to "s").
fn ends_with_ignore_ascii_case(path: &str, suffix: &str) -> bool {
    let n = suffix.chars().count();
    let tail: Vec<char> = path.chars().rev().take(n).collect();
    tail.len() == n
        && tail.iter().rev().zip(suffix.chars()).all(|(&a, b)| {
            brulion_util::unicode::case_fold_char(a) == brulion_util::unicode::case_fold_char(b)
        })
}

/// A drawing file by its name and its start (`HEAD_BYTES`).
pub fn looks_like_drawing_file(path: &str, head: &[u8]) -> bool {
    if ends_with_ignore_ascii_case(path, ".svg") {
        looks_like_excalidraw_svg(head)
    } else if ends_with_ignore_ascii_case(path, ".excalidraw") {
        looks_like_excalidraw_json(head)
    } else if ends_with_ignore_ascii_case(path, ".md") {
        looks_like_excalidraw_markdown(head)
    } else {
        false
    }
}

/// The colour of a foreign element's box in a preview.
pub const FOREIGN_BOX_COLOR: &str = "#868e96";

/// The drawing as a preview shows one Brulion does not edit: a dashed grey box for each foreign
/// element.
pub fn preview_drawing(drawing: &Drawing) -> Drawing {
    if drawing.foreign.is_empty() {
        return drawing.clone();
    }
    let mut out = drawing.clone();
    out.foreign = Vec::new();
    let far = |c: f64| !c.is_finite() || c.abs() > COORDINATE_LIMIT;
    let mut n = 0;
    for v in &drawing.foreign {
        let number = |key: &str| v.get(key).to_double_or(f64::NAN);
        let r = Rect::new(number("x"), number("y"), number("width"), number("height")).normalized();
        if far(r.left()) || far(r.top()) || far(r.right()) || far(r.bottom()) {
            continue;
        }
        let angle = number("angle");
        out.strokes.push(Element {
            r#type: ElementType::Rectangle,
            id: format!("~foreign-{n}"),
            r#box: r,
            angle: if angle.is_finite() { angle } else { 0.0 },
            color: FOREIGN_BOX_COLOR.into(),
            stroke_style: StrokeStyle::Dashed,
            ..Element::default()
        });
        n += 1;
    }
    out
}
