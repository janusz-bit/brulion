//! A diagram's [`Scene`] as SVG text (the HTML export). Safe whatever the note held: the only
//! elements are `<svg>`, `<title>`, `<style>`, `<path>`, `<rect>` and `<text>`; every text is
//! XML-escaped (characters XML forbids left out), colours are validated "#rrggbb" (an alpha as
//! fill-/stroke-opacity), numbers are ours. Never scripts, `<foreignObject>`, event attributes,
//! links or other external references.
//!
//! The attributes hold `light`'s colours; with `dark`, items painted in a role carry classes and
//! the style sheet holds one `@media (prefers-color-scheme: dark)` block of `dark`'s colours, so
//! a browser follows its colour scheme. The class names are fixed (`bmd-f<role>`,
//! `bmd-s<role>`): several diagrams in one page share the same rules.

use crate::common::{parse_hex, to_hex};
use crate::{
    Align, Dash, Item, ItemKind, Paint, Palette, PathOp, PathOpKind, Role, Scene, color_of,
};
use std::collections::BTreeSet;

/// How the SVG is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvgOptions {
    /// The CSS font-family of the text (a constant of the caller's, escaped all the same).
    pub font_family: String,
    /// The <title> when the scene has none.
    pub fallback_title: String,
}

impl Default for SvgOptions {
    fn default() -> Self {
        Self {
            font_family: "system-ui, -apple-system, 'Segoe UI', Roboto, Ubuntu, sans-serif"
                .to_owned(),
            fallback_title: "Diagram".to_owned(),
        }
    }
}

/// Text for an XML text node or attribute: & < > " ' escaped; characters XML forbids (controls
/// but tab, U+FFFE/U+FFFF) left out.
fn xml_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        match c {
            '\u{fffe}' | '\u{ffff}' => {}
            c if c < '\u{20}' && c != '\t' => {}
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

/// A coordinate: at most two decimals, no trailing zeros, never "-0".
fn num(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_owned();
    }
    let mut s = brulion_qt::number_f((v * 100.0).round() / 100.0, 2);
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    if s == "-0" { "0".to_owned() } else { s }
}

fn path_data(path: &[PathOp]) -> String {
    let mut d = String::new();
    for op in path {
        if !d.is_empty() {
            d.push(' ');
        }
        match op.kind {
            PathOpKind::Move => d.push_str(&format!("M{} {}", num(op.p.x), num(op.p.y))),
            PathOpKind::Line => d.push_str(&format!("L{} {}", num(op.p.x), num(op.p.y))),
            PathOpKind::Cubic => d.push_str(&format!(
                "C{} {} {} {} {} {}",
                num(op.c1.x),
                num(op.c1.y),
                num(op.c2.x),
                num(op.c2.y),
                num(op.p.x),
                num(op.p.y)
            )),
            PathOpKind::Close => d.push('Z'),
        }
    }
    d
}

/// ` class="…"` for `classes` (nothing when there are none).
fn class_attribute(classes: &[String]) -> String {
    if classes.is_empty() {
        String::new()
    } else {
        format!(" class=\"{}\"", classes.join(" "))
    }
}

struct Writer<'a> {
    light: &'a Palette,
    dark: Option<&'a Palette>,
    fills: BTreeSet<u8>,
    strokes: BTreeSet<u8>,
}

impl Writer<'_> {
    /// ` fill="#…"` (+ opacity) for `p` (`none` for no paint); the role's class noted in
    /// `classes`.
    fn paint(&mut self, prop: &str, p: &Paint, classes: &mut Vec<String>) -> String {
        // (No colour for no paint either: Role::None without one.)
        let Some(rgba) = parse_hex(&color_of(p, self.light)) else {
            return format!(" {prop}=\"none\"");
        };
        let mut out = format!(" {prop}=\"{}\"", to_hex(&rgba, false));
        if rgba.a < 1.0 {
            out.push_str(&format!(" {prop}-opacity=\"{}\"", num(rgba.a)));
        }
        if self.dark.is_some() && p.color.is_empty() && p.role != Role::None {
            let kind = if prop == "stroke" { 's' } else { 'f' };
            classes.push(format!("bmd-{kind}{}", p.role.0));
            if kind == 's' {
                self.strokes.insert(p.role.0);
            } else {
                self.fills.insert(p.role.0);
            }
        }
        out
    }

    fn item(&mut self, it: &Item) -> String {
        let mut classes = Vec::new();
        if it.kind == ItemKind::Path {
            if it.path.is_empty() {
                return String::new();
            }
            let mut out = format!("<path d=\"{}\"", path_data(&it.path));
            out.push_str(&self.paint("fill", &it.fill, &mut classes));
            out.push_str(&self.paint("stroke", &it.stroke, &mut classes));
            if !it.stroke.is_none() {
                out.push_str(&format!(" stroke-width=\"{}\"", num(it.stroke_width)));
                match it.dash {
                    Dash::Dotted => out.push_str(" stroke-dasharray=\"2 3\""),
                    Dash::Dashed => out.push_str(" stroke-dasharray=\"6 4\""),
                    Dash::Solid => {}
                }
                out.push_str(" stroke-linejoin=\"round\" stroke-linecap=\"round\"");
            }
            return out + &class_attribute(&classes) + "/>\n";
        }
        let mut out = String::new();
        if !it.background.is_none() {
            let mut bg = Vec::new();
            out.push_str(&format!(
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"3\"",
                num(it.rect.x),
                num(it.rect.y),
                num(it.rect.width),
                num(it.rect.height)
            ));
            out.push_str(&self.paint("fill", &it.background, &mut bg));
            out.push_str(&class_attribute(&bg));
            out.push_str("/>\n");
        }
        // The colour and its class, the same on every line.
        let mut fill = self.paint("fill", &it.color, &mut classes);
        fill.push_str(&class_attribute(&classes));
        let top = it.rect.center().y - it.line_height * it.lines.len() as f64 / 2.0;
        let (anchor, x) = match it.align {
            Align::Left => ("start", it.rect.left()),
            Align::Right => ("end", it.rect.right()),
            Align::HCenter => ("middle", it.rect.center().x),
        };
        for (i, line) in it.lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            out.push_str(&format!(
                "<text x=\"{}\" y=\"{}\" font-size=\"{}\" text-anchor=\"{anchor}\" dominant-baseline=\"central\"",
                num(x),
                num(top + (i as f64 + 0.5) * it.line_height),
                num(it.font_size)
            ));
            if it.bold {
                out.push_str(" font-weight=\"bold\"");
            }
            out.push_str(&fill);
            out.push_str(" xml:space=\"preserve\">");
            out.push_str(&xml_text(line));
            out.push_str("</text>\n");
        }
        out
    }

    fn style(&self) -> String {
        let Some(dark) = self.dark else {
            return String::new();
        };
        if self.fills.is_empty() && self.strokes.is_empty() {
            return String::new();
        }
        let mut css = String::from("<style>@media (prefers-color-scheme:dark){");
        let mut rules = |set: &BTreeSet<u8>, kind: &str, prop: &str| {
            for &r in set {
                if let Some(rgba) = parse_hex(&dark[Role(r)]) {
                    css.push_str(&format!(
                        ".bmd-{kind}{r}{{{prop}:{}}}",
                        to_hex(&rgba, false)
                    ));
                }
            }
        };
        rules(&self.fills, "f", "fill");
        rules(&self.strokes, "s", "stroke");
        css + "}</style>\n"
    }
}

/// The SVG of `scene` in `light`'s colours (and `dark`'s for a browser in dark mode).
pub fn to_svg(
    scene: &Scene,
    light: &Palette,
    dark: Option<&Palette>,
    options: &SvgOptions,
) -> String {
    let mut w = Writer {
        light,
        dark,
        fills: BTreeSet::new(),
        strokes: BTreeSet::new(),
    };
    let body: String = scene.items.iter().map(|it| w.item(it)).collect();
    let width = (scene.size.width.max(1.0).ceil() as i32).to_string();
    let height = (scene.size.height.max(1.0).ceil() as i32).to_string();
    let title = if scene.title.is_empty() {
        &options.fallback_title
    } else {
        &scene.title
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" width=\"{width}\" height=\"{height}\" role=\"img\" font-family=\"{}\" class=\"brulion-diagram\">\n<title>{}</title>\n{}{body}</svg>\n",
        xml_text(&options.font_family),
        xml_text(title),
        w.style()
    )
}
