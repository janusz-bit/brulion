//! Vector icons (`src/atrament/scene/vectoricon.h`, docs/ATRAMENT.md "Vector paths and icons"): a
//! monochrome icon read from a subset of SVG — what Brulion's icons (Lucide's, BIcon's) are made of
//! — as vector paths filled and stroked in one colour, the caller's.
//!
//! The subset: <svg> with its viewBox (else width × height, else 24 × 24), <g>, and the shapes
//! <path d>, <rect>, <circle>, <ellipse>, <line>, <polyline>, <polygon>; the presentation
//! attributes fill, stroke, stroke-width, stroke-linecap, stroke-linejoin, stroke-miterlimit,
//! inherited from the elements around (any paint but `none` paints). Path data: every command of
//! SVG 1.1 (M L H V C S Q T A Z, absolute and relative, implicit repeats, flags without
//! separators). Anything else is skipped; malformed input gives the shapes read before the mistake
//! (or nothing), never a panic. Input is bounded (MAX_SVG_BYTES, MAX_PATH_COMMANDS).

use std::sync::{Arc, Mutex};

use atrament_base::{Point, Rect, TRANSPARENT, fmax, pt};

use crate::scene::{ContentMask, PathBuilder, PathPrimitive};
use crate::svgreader::{Numbers, Tag, is_shape, is_space, read_tags, shape_path, view_box_of};
use crate::vectorpath::{
    LineCap, LineJoin, PathTransform, StrokeStyle, VectorPath, fill_contours, stroke_contours,
};

#[derive(Clone, Debug, Default)]
pub struct IconShape {
    pub path: VectorPath,
    pub filled: bool,
    pub stroked: bool,
    /// In the viewBox's units.
    pub stroke: StrokeStyle,
}

/// The icon fitted into a square: what is filled and what is stroked, as path primitives in device
/// px (colour and mask unset; either may have no points).
#[derive(Clone, Debug, Default)]
pub struct Outline {
    pub fill: PathPrimitive,
    pub stroke: PathPrimitive,
}

#[derive(Debug, Default)]
pub struct VectorIcon {
    view_box: Rect,
    shapes: Vec<IconShape>,
    /// The last few sizes' outlines, the most recent last.
    outlines: Mutex<Vec<(f32, Arc<Outline>)>>,
}

/// What a shape inherits from the elements around it.
#[derive(Clone, Debug)]
struct Presentation {
    fill: bool, // SVG's initial fill is black
    stroke: bool,
    style: StrokeStyle,
}

impl Default for Presentation {
    fn default() -> Self {
        Presentation {
            fill: true,
            stroke: false,
            style: StrokeStyle::default(),
        }
    }
}

fn apply_presentation(tag: &Tag, p: &mut Presentation) {
    let paint = |v: &str| {
        let t = v.trim_matches(|c: char| c.is_ascii() && is_space(c as u8));
        !t.is_empty() && t != "none" && t != "transparent"
    };
    if let Some(v) = tag.value("fill") {
        p.fill = paint(v);
    }
    if let Some(v) = tag.value("stroke") {
        p.stroke = paint(v);
    }
    if let Some(v) = tag.value("stroke-width")
        && let Some(w) = Numbers::new(v).number()
        && w >= 0.0
    {
        p.style.width = w;
    }
    if let Some(v) = tag.value("stroke-linecap") {
        p.style.cap = match v {
            "round" => LineCap::Round,
            "square" => LineCap::Square,
            _ => LineCap::Butt,
        };
    }
    if let Some(v) = tag.value("stroke-linejoin") {
        p.style.join = match v {
            "round" => LineJoin::Round,
            "bevel" => LineJoin::Bevel,
            _ => LineJoin::Miter,
        };
    }
    if let Some(v) = tag.value("stroke-miterlimit")
        && let Some(m) = Numbers::new(v).number()
        && m >= 1.0
    {
        p.style.miter_limit = m;
    }
}

/// Path data (`d`) into `path`, in its units; false when it stopped at a mistake (what came before
/// it stays, as SVG renders a path up to its first error).
pub fn parse_svg_path_data(d: &str, path: &mut VectorPath) -> bool {
    let mut n = Numbers::new(d);
    let mut command = 0u8;
    let mut current = Point::default();
    let mut start = Point::default();
    let mut last_control = Point::default(); // the previous curve's second control point
    let mut last_command = 0u8;
    let mut commands = 0usize;
    while !n.at_end() {
        commands += 1;
        if commands > VectorIcon::MAX_PATH_COMMANDS {
            return false;
        }
        let next = n.peek();
        if next.is_ascii_alphabetic() {
            command = n.take();
        } else if command == 0 || command == b'Z' || command == b'z' || !n.number_ahead() {
            return false; // numbers before any command, or after Z
        }
        let relative = command.is_ascii_lowercase();
        let upper = command.to_ascii_uppercase();
        let base = if relative { current } else { Point::default() };
        macro_rules! nums {
            ($k:literal) => {{
                let mut v = [0.0f32; $k];
                for x in v.iter_mut() {
                    match n.number() {
                        Some(r) => *x = r,
                        None => return false,
                    }
                }
                v
            }};
        }
        match upper {
            b'M' => {
                let v = nums!(2);
                current = base + pt(v[0], v[1]);
                start = current;
                path.move_to(current);
                // Further pairs are lines.
                command = if relative { b'l' } else { b'L' };
                last_command = b'M';
                continue;
            }
            b'L' => {
                let v = nums!(2);
                current = base + pt(v[0], v[1]);
                path.line_to(current);
            }
            b'H' => {
                let v = nums!(1);
                current = pt(if relative { current.x } else { 0.0 } + v[0], current.y);
                path.line_to(current);
            }
            b'V' => {
                let v = nums!(1);
                current = pt(current.x, if relative { current.y } else { 0.0 } + v[0]);
                path.line_to(current);
            }
            b'C' => {
                let v = nums!(6);
                let c1 = base + pt(v[0], v[1]);
                let c2 = base + pt(v[2], v[3]);
                current = base + pt(v[4], v[5]);
                path.cubic_to(c1, c2, current);
                last_control = c2;
                last_command = b'C';
                continue;
            }
            b'S' => {
                let v = nums!(4);
                let c1 = if last_command == b'C' {
                    current * 2.0 - last_control
                } else {
                    current
                };
                let c2 = base + pt(v[0], v[1]);
                current = base + pt(v[2], v[3]);
                path.cubic_to(c1, c2, current);
                last_control = c2;
                last_command = b'C';
                continue;
            }
            b'Q' => {
                let v = nums!(4);
                let c = base + pt(v[0], v[1]);
                current = base + pt(v[2], v[3]);
                path.quad_to(c, current);
                last_control = c;
                last_command = b'Q';
                continue;
            }
            b'T' => {
                let v = nums!(2);
                let c = if last_command == b'Q' {
                    current * 2.0 - last_control
                } else {
                    current
                };
                current = base + pt(v[0], v[1]);
                path.quad_to(c, current);
                last_control = c;
                last_command = b'Q';
                continue;
            }
            b'A' => {
                let v = nums!(3);
                let Some(large) = n.flag() else { return false };
                let Some(sweep) = n.flag() else { return false };
                let p = nums!(2);
                current = base + pt(p[0], p[1]);
                path.arc_to(v[0], v[1], v[2], large, sweep, current);
            }
            b'Z' => {
                path.close();
                current = start;
            }
            _ => return false,
        }
        last_command = upper;
    }
    true
}

impl VectorIcon {
    pub const MAX_SVG_BYTES: usize = 256 * 1024;
    pub const MAX_PATH_COMMANDS: usize = 20000;

    /// The icon of an SVG document's text; None when it holds no <svg> or nothing to draw.
    pub fn parse_svg(svg: &str) -> Option<Arc<VectorIcon>> {
        if svg.len() > Self::MAX_SVG_BYTES {
            return None;
        }
        let tags = read_tags(svg);
        let mut icon = VectorIcon::default();
        let mut stack: Vec<Presentation> = Vec::new();
        let mut skipped = 0i32; // inside an element whose content is never drawn
        let mut in_svg = false;
        let mut commands = 0usize;
        for tag in &tags {
            let name = tag.name;
            if tag.closing {
                if skipped > 0 {
                    skipped -= 1;
                    continue;
                }
                if matches!(name, "g" | "svg" | "a") && !stack.is_empty() {
                    stack.pop();
                }
                continue;
            }
            if skipped > 0 {
                if !tag.self_closing {
                    skipped += 1;
                }
                continue;
            }
            let inherited = || stack.last().cloned().unwrap_or_default();
            if name == "svg" {
                let mut p = inherited();
                apply_presentation(tag, &mut p);
                if !in_svg {
                    in_svg = true;
                    icon.view_box = view_box_of(tag, 24.0);
                }
                if !tag.self_closing {
                    stack.push(p);
                }
                continue;
            }
            if !in_svg {
                continue;
            }
            if name == "g" || name == "a" {
                let mut p = inherited();
                apply_presentation(tag, &mut p);
                if !tag.self_closing {
                    stack.push(p);
                }
                continue;
            }
            if !is_shape(name) {
                // defs, clipPath, mask, symbol, text, style…: nothing of it is drawn here.
                if !tag.self_closing {
                    skipped += 1;
                }
                continue;
            }
            let mut p = inherited();
            apply_presentation(tag, &mut p);
            let mut s = IconShape::default();
            s.filled = shape_path(tag, &mut s.path, &mut commands) && p.fill;
            s.stroked = p.stroke && p.style.width > 0.0;
            s.stroke = p.style;
            if !tag.self_closing {
                skipped += 1; // (a shape's children are not drawn)
            }
            if !s.path.is_empty() && (s.filled || s.stroked) {
                icon.shapes.push(s);
            }
            if commands > Self::MAX_PATH_COMMANDS {
                break;
            }
        }
        if icon.shapes.is_empty() {
            return None;
        }
        Some(Arc::new(icon))
    }

    pub fn view_box(&self) -> Rect {
        self.view_box
    }
    pub fn shapes(&self) -> &[IconShape] {
        &self.shapes
    }

    /// The icon fitted into a square of `side` device px with its top-left at the origin. The
    /// outlines of the last four sizes are kept.
    pub fn outline(&self, side: f32) -> Arc<Outline> {
        if !(side > 0.0) || !side.is_finite() {
            return Arc::new(Outline::default());
        }
        let mut outlines = self.outlines.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = outlines.iter().position(|(s, _)| *s == side) {
            // The most recent last.
            outlines[i..].rotate_left(1);
            return outlines.last().expect("just found").1.clone();
        }
        let vb = self.view_box;
        let scale = side / fmax(vb.width(), vb.height());
        let t = PathTransform {
            scale,
            offset: pt(
                (side - vb.width() * scale) / 2.0 - vb.left() * scale,
                (side - vb.height() * scale) / 2.0 - vb.top() * scale,
            ),
        };
        // Small icons need finer curves than a page's paths.
        let tolerance = 0.08;
        let mut fill = PathBuilder::new();
        let mut stroke = PathBuilder::new();
        for s in &self.shapes {
            let contours = s.path.flatten(&t, tolerance);
            if s.filled {
                fill_contours(&contours, &mut fill);
            }
            if s.stroked {
                let mut style = s.stroke.clone();
                style.width *= scale;
                for d in &mut style.dashes {
                    *d *= scale;
                }
                style.dash_offset *= scale;
                stroke_contours(&contours, &style, &mut stroke, tolerance);
            }
        }
        let out = Arc::new(Outline {
            fill: fill.build(TRANSPARENT, ContentMask::default()),
            stroke: stroke.build(TRANSPARENT, ContentMask::default()),
        });
        outlines.push((side, out.clone()));
        const SIZES_KEPT: usize = 4;
        if outlines.len() > SIZES_KEPT {
            outlines.remove(0);
        }
        out
    }
}
