//! The SVG file of a drawing (`drawing/svgwrite.h`): a picture every program shows, with the
//! Excalidraw scene embedded as excalidraw.com's "Embed scene" export does, so Brulion and
//! excalidraw.com open it as a drawing again. Written byte for byte as the C++ writes it (R8).
//! [`svg_with_scene`] embeds a scene in a picture another program drew of it.

use std::collections::HashMap;
use std::f64::consts::PI;

use brulion_qtjson::Object;

use crate::backdrop::backdrop_index;
use crate::excalidraw::{HEAD_BYTES, encode_payload, find, scene_json};
use crate::geom::Rect;
use crate::geometry::{
    DRAWING_HATCH_LINES, MAX_HATCH_LINES, dash_pattern, element_center, element_shape, path_to_svg,
    text_lines, x86_i32,
};
use crate::model::*;
use crate::number::format_number;
use crate::palette::{
    FALLBACK_INK, dark_color, display_ink, display_paper, display_rule, parse_color,
};
use crate::stroke::{outline_options, outline_to_svg_path, stroke_outline};

/// Room around the strokes in the picture (scene units).
pub const SVG_MARGIN: f64 = 16.0;
/// The picture of a drawing without strokes.
pub const EMPTY_WIDTH: i32 = 320;
pub const EMPTY_HEIGHT: i32 = 180;
/// The placeholder of a picture without its file.
pub const IMAGE_PLACEHOLDER_FILL: &str = "#e9ecef";
pub const IMAGE_PLACEHOLDER_EDGE: &str = "#adb5bd";

/// What the app adds to a drawing's picture.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SvgOptions {
    /// Pictures shown instead of the image elements' own (file id → a data URL): the dark
    /// raster of a Dark drawing's backdrop.
    pub picture_images: HashMap<String, String>,
}

/// A colour as written into an SVG attribute: "#rgb", "#rrggbb" or "#rrggbbaa", or `fallback`.
pub fn safe_color(color: &str, fallback: &str) -> String {
    if parse_color(color).is_some() {
        brulion_util::unicode::to_lower(qt_trimmed(color))
    } else {
        fallback.to_owned()
    }
}

/// The scene area the picture shows (its root's width and height).
pub fn picture_rect(drawing: &Drawing) -> Rect {
    let content = bounds(drawing);
    let (mut left, mut top, mut right, mut bottom) =
        (0.0, 0.0, f64::from(EMPTY_WIDTH), f64::from(EMPTY_HEIGHT));
    if !content.is_empty() || !drawing.strokes.is_empty() {
        left = (content.left() - SVG_MARGIN).floor();
        top = (content.top() - SVG_MARGIN).floor();
        right = (content.right() + SVG_MARGIN).ceil();
        bottom = (content.bottom() + SVG_MARGIN).ceil();
    }
    Rect::new(
        left,
        top,
        f64::from(x86_i32(qclamp(right - left, 1.0, 1e9))),
        f64::from(x86_i32(qclamp(bottom - top, 1.0, 1e9))),
    )
}

/// Text for an SVG text node or attribute: & < > " ' escaped; characters XML forbids (controls
/// but tab, U+FFFE, U+FFFF) left out.
fn xml_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        let u = u32::from(c);
        if u == 0xfffe || u == 0xffff || (u < 0x20 && c != '\t') {
            continue;
        }
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

const SVG_SOURCE_COMMENT: &[u8] = b"<!-- svg-source:excalidraw -->";
const PAYLOAD_TYPE_COMMENT: &[u8] = b"<!-- payload-type:application/vnd.excalidraw+json -->";

fn scene_metadata(scene_json: &[u8]) -> Vec<u8> {
    let mut out = b"<metadata>".to_vec();
    out.extend_from_slice(PAYLOAD_TYPE_COMMENT);
    out.extend_from_slice(b"<!-- payload-version:2 --><!-- payload-start -->");
    out.extend_from_slice(&encode_payload(scene_json));
    out.extend_from_slice(b"<!-- payload-end --></metadata>");
    out
}

/// The length of the Excalidraw payload at `from` as Excalidraw writes it; 0 when anything else
/// is there.
fn payload_length(bytes: &[u8], from: usize) -> usize {
    let mut i = from;
    let skip = |i: &mut usize, text: &[u8]| {
        if bytes[*i..].starts_with(text) {
            *i += text.len();
            true
        } else {
            false
        }
    };
    let skip_space = |i: &mut usize| {
        while *i < bytes.len() && matches!(bytes[*i], b' ' | b'\t' | b'\n' | b'\r') {
            *i += 1;
        }
    };
    if !skip(&mut i, PAYLOAD_TYPE_COMMENT) {
        return 0;
    }
    skip_space(&mut i);
    if skip(&mut i, b"<!-- payload-version:") {
        let digits = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == digits || !skip(&mut i, b" -->") {
            return 0;
        }
        skip_space(&mut i);
    }
    if !skip(&mut i, b"<!-- payload-start -->") {
        return 0;
    }
    while i < bytes.len() {
        let c = bytes[i];
        if !(c.is_ascii_alphanumeric()
            || matches!(c, b'+' | b'/' | b'=' | b' ' | b'\t' | b'\n' | b'\r'))
        {
            break;
        }
        i += 1;
    }
    if skip(&mut i, b"<!-- payload-end -->") {
        i - from
    } else {
        0
    }
}

fn rules_path(background: Background, picture: &Rect, w: &str, h: &str) -> String {
    if background == Background::Plain {
        return String::new();
    }
    let spacing = if background == Background::Lines {
        LINE_SPACING
    } else {
        GRID_SPACING
    };
    let dx = -picture.left();
    let dy = -picture.top();
    const MAX_RULES: f64 = 100000.0;
    let rules = |from: f64, to: f64, line: &mut dyn FnMut(f64)| {
        let first = (from / spacing).ceil();
        let count = (to / spacing).ceil() - first;
        if !first.is_finite() || !(count > 0.0) || count > MAX_RULES {
            return;
        }
        for i in 0..(count as i32) {
            line((first + f64::from(i)) * spacing);
        }
    };
    let mut d = String::new();
    rules(picture.top(), picture.bottom(), &mut |y| {
        d += &format!("M0,{}H{w}", format_number(y + dy, 2));
    });
    if background == Background::Grid {
        rules(picture.left(), picture.right(), &mut |x| {
            d += &format!("M{},0V{h}", format_number(x + dx, 2));
        });
    }
    d
}

/// The data URL of the picture `file_id` in a scene's files when it is one Brulion draws.
pub fn safe_data_url(files: &Object, file_id: &str) -> String {
    if file_id.is_empty() {
        return String::new();
    }
    safe_image_data_url(&files.value(file_id).get("dataURL").to_qstring())
}

/// `url` when it is a base64 data URL of a PNG, JPEG, GIF, WebP or SVG, else "".
pub fn safe_image_data_url(url: &str) -> String {
    const PREFIXES: [&str; 5] = [
        "data:image/png;base64,",
        "data:image/jpeg;base64,",
        "data:image/gif;base64,",
        "data:image/webp;base64,",
        "data:image/svg+xml;base64,",
    ];
    for prefix in PREFIXES {
        let Some(data) = url.strip_prefix(prefix) else {
            continue;
        };
        let base64 = data
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'+' || c == b'/' || c == b'=');
        return if base64 && !data.is_empty() {
            url.to_owned()
        } else {
            String::new()
        };
    }
    String::new()
}

/// The CSS font-family of Excalidraw's font family.
pub fn font_family_css(family: i32) -> &'static str {
    match family {
        1 => "Virgil, Excalifont, sans-serif",
        2 => "Helvetica, Arial, sans-serif",
        3 => "Cascadia, monospace",
        5 => "Excalifont, Virgil, sans-serif",
        6 => "Nunito, sans-serif",
        7 => "Lilita One, sans-serif",
        8 => "Comic Shanns, monospace",
        9 => "Liberation Sans, Arial, sans-serif",
        _ => "sans-serif",
    }
}

/// Excalidraw's monospace families (3 Cascadia, 8 Comic Shanns).
pub fn is_monospace_family(family: i32) -> bool {
    family == 3 || family == 8
}

/// The classes of an Auto picture and the style sheet they make.
struct Classes {
    auto_theme: bool,
    css: String,
    ink: Vec<String>,
    stroke: Vec<String>,
    fill: Vec<String>,
    highlighter: Vec<i32>,
}

#[derive(Clone, Copy)]
enum Kind {
    Ink,
    Stroke,
    Fill,
}

impl Classes {
    fn class_attr(&self, classes: &str) -> String {
        let c = qt_trimmed(classes);
        if !self.auto_theme || c.is_empty() {
            String::new()
        } else {
            format!(" class=\"{c}\"")
        }
    }

    fn class_of(&mut self, kind: Kind, color: &str) -> String {
        if !self.auto_theme {
            return String::new();
        }
        let (list, prefix, property) = match kind {
            Kind::Ink => (&mut self.ink, "k", "fill"),
            Kind::Stroke => (&mut self.stroke, "s", "stroke"),
            Kind::Fill => (&mut self.fill, "f", "fill"),
        };
        let n = match list.iter().position(|c| c == color) {
            Some(n) => n,
            None => {
                list.push(color.to_owned());
                let n = list.len() - 1;
                self.css += &format!(".{prefix}{n}{{{property}:{}}}", dark_color(color, color));
                n
            }
        };
        format!("{prefix}{n}")
    }
}

/// The file of a drawing (UTF-8). Foreign elements are kept in the scene but not drawn.
pub fn to_svg(drawing: &Drawing, options: &SvgOptions) -> Vec<u8> {
    let picture = picture_rect(drawing);
    let dx = -picture.left();
    let dy = -picture.top();
    let w = x86_i32(picture.w).to_string();
    let h = x86_i32(picture.h).to_string();
    let backdrop = backdrop_index(drawing);
    let dark_backdrop = if backdrop.is_some() && drawing.theme == PaperTheme::Dark {
        safe_image_data_url(
            options
                .picture_images
                .get(&drawing.strokes[0].file_id)
                .map_or("", String::as_str),
        )
    } else {
        String::new()
    };
    let dark =
        drawing.theme == PaperTheme::Dark && (backdrop.is_none() || !dark_backdrop.is_empty());
    let auto_theme = drawing.theme == PaperTheme::Auto && backdrop.is_none();

    let images = drawing
        .strokes
        .iter()
        .any(|s| s.r#type == ElementType::Image);
    let mut svg = format!(
        "<svg version=\"1.1\" xmlns=\"http://www.w3.org/2000/svg\"{} viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\">\n",
        if images {
            " xmlns:xlink=\"http://www.w3.org/1999/xlink\""
        } else {
            ""
        }
    );
    svg += std::str::from_utf8(SVG_SOURCE_COMMENT).unwrap_or_default();
    svg.push('\n');
    svg += &String::from_utf8_lossy(&scene_metadata(&scene_json(drawing)));
    svg.push('\n');

    let mut cls = Classes {
        auto_theme,
        css: String::new(),
        ink: Vec::new(),
        stroke: Vec::new(),
        fill: Vec::new(),
        highlighter: Vec::new(),
    };
    let mut body = String::new();

    let paper = if dark {
        display_paper(&drawing.paper, true)
    } else {
        safe_color(&drawing.paper, "")
    };
    if !paper.is_empty() {
        body += &format!(
            "<rect x=\"0\" y=\"0\" width=\"{w}\" height=\"{h}\" fill=\"{paper}\"{}/>\n",
            cls.class_attr("p")
        );
        if auto_theme {
            cls.css += &format!(".p{{fill:{}}}", display_paper(&paper, true));
        }
    }

    let d = rules_path(drawing.background, &picture, &w, &h);
    if !d.is_empty() {
        body += &format!(
            "<path d=\"{d}\" fill=\"none\" stroke=\"{}\" stroke-width=\"1\"{}/>\n",
            display_rule(dark, &drawing.paper),
            cls.class_attr("r")
        );
        if auto_theme {
            cls.css += &format!(".r{{stroke:{}}}", display_rule(true, &drawing.paper));
        }
    }

    let shown = |color: &str| {
        if dark {
            dark_color(color, color)
        } else {
            color.to_owned()
        }
    };
    let mut hatch_budget = DRAWING_HATCH_LINES;
    for (index, s) in drawing.strokes.iter().enumerate() {
        let color = safe_color(&s.color, FALLBACK_INK);
        let fill_color = if qt_trimmed(&s.fill) == "transparent" {
            String::new()
        } else {
            safe_color(&s.fill, "")
        };
        let opacity = s.opacity.clamp(0, 100);
        let center = element_center(s);
        let rotated = s.angle != 0.0 && s.angle.is_finite();
        let rotation = if rotated {
            format!(
                "rotate({} {} {})",
                format_number(s.angle * 180.0 / PI, 2),
                format_number(center.x + dx, 2),
                format_number(center.y + dy, 2)
            )
        } else {
            String::new()
        };
        let mut part = String::new();
        if s.r#type == ElementType::Freedraw {
            let outline = stroke_outline(
                &s.points,
                &outline_options(s.width, s.simulate_pressure, true),
            );
            let d = outline_to_svg_path(&outline, dx, dy);
            if d.is_empty() {
                continue;
            }
            if !fill_color.is_empty() && s.points.len() >= 3 {
                let shape = element_shape(s, false, MAX_HATCH_LINES);
                part += &format!(
                    "<path d=\"{}\" fill=\"{}\"",
                    path_to_svg(&shape.area, dx, dy),
                    shown(&fill_color)
                );
                if opacity < 100 {
                    part += &format!(
                        " fill-opacity=\"{}\"",
                        format_number(f64::from(opacity) / 100.0, 2)
                    );
                }
                let c = cls.class_of(Kind::Fill, &fill_color);
                part += &cls.class_attr(&c);
                part += "/>\n";
            }
            let ink = display_ink(&s.color, s.opacity, s.tool, true);
            part += &format!(
                "<path d=\"{d}\" fill=\"{}\"",
                if dark {
                    ink.color.as_str()
                } else {
                    color.as_str()
                }
            );
            let shown_opacity = if dark { ink.opacity } else { opacity };
            if shown_opacity < 100 {
                part += &format!(
                    " fill-opacity=\"{}\"",
                    format_number(f64::from(shown_opacity) / 100.0, 2)
                );
            }
            if auto_theme && s.tool == Tool::Highlighter {
                let n = match cls.highlighter.iter().position(|&o| o == ink.opacity) {
                    Some(n) => n,
                    None => {
                        cls.highlighter.push(ink.opacity);
                        let n = cls.highlighter.len() - 1;
                        cls.css += &format!(
                            ".h{n}{{fill-opacity:{}}}",
                            format_number(f64::from(ink.opacity) / 100.0, 2)
                        );
                        n
                    }
                };
                part += &cls.class_attr(&format!("h{n}"));
            } else {
                let c = cls.class_of(Kind::Ink, &color);
                part += &cls.class_attr(&c);
            }
            part += "/>\n";
            if rotated {
                body += &format!("<g transform=\"{rotation}\">\n{part}</g>\n");
            } else {
                body += &part;
            }
            continue;
        }
        let shape = element_shape(s, false, MAX_HATCH_LINES.min(hatch_budget));
        hatch_budget -= shape.hatch.len().min(hatch_budget);
        let stroke_width = format_number(s.width.max(0.05), 2);
        let mut dash_attr = String::new();
        for v in dash_pattern(s) {
            dash_attr += if dash_attr.is_empty() {
                " stroke-dasharray=\""
            } else {
                " "
            };
            dash_attr += &format_number(v, 2);
        }
        if !dash_attr.is_empty() {
            dash_attr.push('"');
        }
        if !shape.area.is_empty() && !fill_color.is_empty() {
            let c = cls.class_of(Kind::Fill, &fill_color);
            part += &format!(
                "<path d=\"{}\" fill=\"{}\"{}/>\n",
                path_to_svg(&shape.area, dx, dy),
                shown(&fill_color),
                cls.class_attr(&c)
            );
        }
        if !shape.hatch.is_empty() && !fill_color.is_empty() {
            let mut d = String::new();
            for l in &shape.hatch {
                d += &format!(
                    "M{},{}L{},{}",
                    format_number(l.p1.x + dx, 2),
                    format_number(l.p1.y + dy, 2),
                    format_number(l.p2.x + dx, 2),
                    format_number(l.p2.y + dy, 2)
                );
            }
            let c = cls.class_of(Kind::Stroke, &fill_color);
            part += &format!(
                "<path d=\"{d}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\"{}/>\n",
                shown(&fill_color),
                format_number(shape.hatch_width.max(0.05), 2),
                cls.class_attr(&c)
            );
        }
        if !shape.outline.is_empty() {
            let c = cls.class_of(Kind::Stroke, &color);
            part += &format!(
                "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{stroke_width}\"{dash_attr} stroke-linecap=\"round\" stroke-linejoin=\"round\"{}/>\n",
                path_to_svg(&shape.outline, dx, dy),
                shown(&color),
                cls.class_attr(&c)
            );
        }
        for (i, head) in shape.heads.iter().enumerate() {
            let full = shape.head_filled.get(i).copied().unwrap_or(false);
            let ink_class = if full {
                cls.class_of(Kind::Ink, &color) + " "
            } else {
                String::new()
            };
            let classes = ink_class + &cls.class_of(Kind::Stroke, &color);
            part += &format!(
                "<path d=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{stroke_width}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"{}/>\n",
                path_to_svg(head, dx, dy),
                if full {
                    shown(&color)
                } else {
                    "none".to_owned()
                },
                shown(&color),
                cls.class_attr(&classes)
            );
        }
        if s.r#type == ElementType::Text {
            let anchor = match s.text_align {
                TextAlign::Center => " text-anchor=\"middle\"",
                TextAlign::Right => " text-anchor=\"end\"",
                TextAlign::Left => "",
            };
            let c = cls.class_of(Kind::Ink, &color);
            let class = cls.class_attr(&c);
            for line in text_lines(s) {
                if line.text.is_empty() {
                    continue;
                }
                part += &format!(
                    "<text x=\"{}\" y=\"{}\" font-family=\"{}\" font-size=\"{}\" fill=\"{}\"{anchor} xml:space=\"preserve\"{class}>{}</text>\n",
                    format_number(line.baseline.x + dx, 2),
                    format_number(line.baseline.y + dy, 2),
                    font_family_css(s.font_family),
                    format_number(s.font_size, 2),
                    shown(&color),
                    xml_text(&line.text)
                );
            }
        } else if s.r#type == ElementType::Image {
            let r = s.r#box;
            let box_attr = format!(
                "x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
                format_number(r.x + dx, 2),
                format_number(r.y + dy, 2),
                format_number(r.w, 2),
                format_number(r.h, 2)
            );
            let url = if Some(index) == backdrop && dark {
                dark_backdrop.clone()
            } else {
                safe_data_url(&drawing.files, &s.file_id)
            };
            if !url.is_empty() {
                let c = r.center();
                let mirror = if s.flip_x || s.flip_y {
                    format!(
                        " transform=\"translate({} {}) scale({} {}) translate({} {})\"",
                        format_number(c.x + dx, 2),
                        format_number(c.y + dy, 2),
                        if s.flip_x { "-1" } else { "1" },
                        if s.flip_y { "-1" } else { "1" },
                        format_number(-(c.x + dx), 2),
                        format_number(-(c.y + dy), 2)
                    )
                } else {
                    String::new()
                };
                part += &format!(
                    "<image {box_attr}{mirror} preserveAspectRatio=\"none\" xlink:href=\"{url}\"/>\n"
                );
            } else {
                let classes = cls.class_of(Kind::Fill, IMAGE_PLACEHOLDER_FILL)
                    + " "
                    + &cls.class_of(Kind::Stroke, IMAGE_PLACEHOLDER_EDGE);
                part += &format!(
                    "<rect {box_attr} fill=\"{}\" stroke=\"{}\" stroke-width=\"1\"{}/>\n",
                    shown(IMAGE_PLACEHOLDER_FILL),
                    shown(IMAGE_PLACEHOLDER_EDGE),
                    cls.class_attr(&classes)
                );
            }
        }
        if part.is_empty() {
            continue;
        }
        if rotated || opacity < 100 {
            body += "<g";
            if rotated {
                body += &format!(" transform=\"{rotation}\"");
            }
            if opacity < 100 {
                body += &format!(
                    " opacity=\"{}\"",
                    format_number(f64::from(opacity) / 100.0, 2)
                );
            }
            body += &format!(">\n{part}</g>\n");
        } else {
            body += &part;
        }
    }
    if auto_theme && !cls.css.is_empty() {
        svg += &format!(
            "<style>@media (prefers-color-scheme: dark){{{}}}</style>\n",
            cls.css
        );
    }
    svg += &body;
    svg += "</svg>\n";
    svg.into_bytes()
}

/// `picture` with `drawing`'s scene embedded (see the C++ header); `None` — use [`to_svg`] —
/// when the picture cannot take it.
pub fn svg_with_scene(picture: &[u8], drawing: &Drawing) -> Option<Vec<u8>> {
    svg_with_scene_json(picture, &scene_json(drawing))
}

/// The same with the scene's JSON as given.
pub fn svg_with_scene_json(picture: &[u8], scene_json: &[u8]) -> Option<Vec<u8>> {
    let bom = if picture.starts_with(b"\xEF\xBB\xBF") {
        3
    } else {
        0
    };
    const TAG_LIMIT: usize = HEAD_BYTES - 512;
    let head = &picture[bom..picture.len().min(TAG_LIMIT).max(bom)];
    let text: Vec<u16> = brulion_qt::from_utf8(head).encode_utf16().collect();
    let root = crate::xml::first_start_tag(&text)?;
    if root.name != "svg" {
        return None;
    }
    let end = root.end;
    if end < 2
        || end > text.len()
        || text[end - 1] != u16::from(b'>')
        || text[end - 2] == u16::from(b'/')
        || crate::xml::first_start_tag(&text[..end]).is_none()
        || crate::xml::first_start_tag(&text[..end - 1]).is_some()
    {
        return None;
    }
    let before = String::from_utf16_lossy(&text[..end]).into_bytes();
    if !head.starts_with(&before) || find(&before, b"payload-", 0).is_some() {
        return None;
    }
    for size in ["width", "height"] {
        let value = root
            .attributes
            .iter()
            .find(|(name, _)| name == size)
            .map_or("", |(_, v)| v.as_str());
        let value = qt_trimmed(value);
        let value = value.strip_suffix("px").unwrap_or(value);
        if let Some(v) = brulion_qt::to_double(value)
            && !(v > 0.0)
        {
            return None;
        }
    }
    let at = bom + before.len();
    const PAYLOAD_TYPE: &[u8] = b"payload-type:application/vnd.excalidraw+json";
    const COMMENT_START: usize = 5;
    let mut rest = Vec::with_capacity(picture.len() - at);
    let mut copied = at;
    let mut marker = find(picture, PAYLOAD_TYPE, at);
    while let Some(m) = marker {
        let length = if m >= COMMENT_START && m - COMMENT_START >= copied {
            payload_length(picture, m - COMMENT_START)
        } else {
            0
        };
        if length == 0 {
            return None;
        }
        let from = m - COMMENT_START;
        rest.extend_from_slice(&picture[copied..from]);
        copied = from + length;
        marker = find(picture, PAYLOAD_TYPE, copied);
    }
    rest.extend_from_slice(&picture[copied..]);
    if copied != at {
        let tail = &picture[at..];
        let count = |hay: &[u8], needle: &[u8]| {
            let mut n = 0;
            let mut from = 0;
            while let Some(i) = find(hay, needle, from) {
                n += 1;
                from = i + 1;
            }
            n
        };
        if find(&rest, PAYLOAD_TYPE, 0).is_some()
            || count(&rest, b"]]>") != count(tail, b"]]>")
            || count(&rest, b"?>") != count(tail, b"?>")
        {
            return None;
        }
    }
    let metadata = scene_metadata(scene_json);
    let mut out =
        Vec::with_capacity(at + SVG_SOURCE_COMMENT.len() + metadata.len() + rest.len() + 3);
    out.extend_from_slice(&picture[..at]);
    out.push(b'\n');
    if find(&rest, SVG_SOURCE_COMMENT, 0).is_none() {
        out.extend_from_slice(SVG_SOURCE_COMMENT);
        out.push(b'\n');
    }
    out.extend_from_slice(&metadata);
    out.push(b'\n');
    out.extend_from_slice(&rest);
    Some(out)
}
