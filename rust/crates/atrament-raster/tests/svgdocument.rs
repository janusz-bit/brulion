//! `tests/atrament/raster/tst_atrament_svgdocument.cpp`, ported: SVG documents drawn by the CPU
//! renderer against the C++ golden images themselves (`tests/atrament/raster/goldens/svg-*.png`,
//! within 2 levels a channel); what is beyond the subset (text, gradients, <use>, images, filters,
//! CSS, scripts, external references) not supported; malformed and oversized input.

use std::path::Path;
use std::sync::Arc;

use atrament_base::*;
use atrament_raster::{RasterRenderer, RasterTarget};
use atrament_scene::*;

/// The document drawn into a w × h target (white), fitted into it.
fn draw(doc: &SvgDocument, w: i32, h: i32) -> RasterTarget {
    let mut scene = Scene::new();
    for p in doc.paint(Rect::from_xywh(0.0, 0.0, w as f32, h as f32)) {
        scene.insert(p);
    }
    let atlas = Atlas::default();
    let mut t = RasterTarget::new(w, h);
    RasterRenderer::new().render_target(&scene, &atlas, &mut t, WHITE, None);
    t
}

/// The C++ golden (Qt saved the premultiplied frame as a straight-alpha PNG) premultiplied again,
/// as the C++ test's `convertToFormat(Format_RGBA8888_Premultiplied)` does.
fn golden(name: &str) -> (u32, u32, Vec<u8>) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/atrament/raster/goldens")
        .join(format!("svg-{name}.png"));
    let file = std::io::BufReader::new(std::fs::File::open(&path).expect("a C++ golden"));
    let mut decoder = png::Decoder::new(file);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().expect("a PNG");
    let mut buf = vec![0; reader.output_buffer_size().expect("its size")];
    let info = reader.next_frame(&mut buf).expect("its pixels");
    buf.truncate(info.buffer_size());
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        other => panic!("{other:?}"),
    };
    let premultiplied = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, a]| {
            let p = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
            [p(r), p(g), p(b), a]
        })
        .collect();
    (info.width, info.height, premultiplied)
}

/// The frame against the C++ golden within 2 levels a channel.
fn compare_golden(t: &RasterTarget, name: &str) {
    let (w, h, want) = golden(name);
    assert_eq!((w as i32, h as i32), (t.width, t.height), "{name}");
    let got: &[u8] = bytemuck::cast_slice(&t.pixels);
    let worst = got
        .iter()
        .zip(&want)
        .map(|(a, b)| (*a as i32 - *b as i32).abs())
        .max()
        .unwrap_or(0);
    assert!(worst <= 2, "{name}: {worst} levels");
}

fn at(t: &RasterTarget, x: i32, y: i32) -> Pixel {
    t.at(x, y)
}

fn doc(svg: &str) -> Option<Arc<SvgDocument>> {
    SvgDocument::parse(svg)
}

fn px(r: u8, g: u8, b: u8, a: u8) -> Pixel {
    Pixel::new(r, g, b, a)
}

/// The primitives of `elements` in a 20 × 20 document drawn at its size.
fn painted(elements: &str) -> Vec<PathPrimitive> {
    doc(&format!("<svg viewBox='0 0 20 20'>{elements}</svg>"))
        .unwrap()
        .paint(Rect::from_xywh(0.0, 0.0, 20.0, 20.0))
}

/// The first shape's stroke style.
fn style_of(attributes: &str) -> StrokeStyle {
    doc(&format!(
        "<svg><line x2='5' stroke='black' {attributes}/></svg>"
    ))
    .unwrap()
    .shapes()[0]
        .style
        .clone()
}

fn near(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < 1e-4 && (a.y - b.y).abs() < 1e-4
}

#[test]
fn size_of_the_document() {
    let size_of = |s: &str| doc(s).unwrap().size();
    assert_eq!(size_of("<svg width='120' height='80'/>"), size(120., 80.));
    assert_eq!(
        size_of("<svg width='120px' height='80px'/>"),
        size(120., 80.)
    );
    assert_eq!(size_of("<svg viewBox='0 0 40 30'/>"), size(40., 30.));
    assert_eq!(
        size_of("<svg width='100' viewBox='0 0 40 20'/>"),
        size(100., 50.)
    ); // the other from the ratio
    assert_eq!(size_of("<svg/>"), size(300., 150.)); // an <img>'s default
    assert_eq!(
        size_of("<svg width='50%' viewBox='0 0 40 30'/>"),
        size(40., 30.)
    ); // relative: the viewBox's
    assert_eq!(
        doc("<svg viewBox='5 5 40 30'/>").unwrap().view_box(),
        Rect::from_xywh(5., 5., 40., 30.)
    );
    assert_eq!(size_of("<svg height='50'/>"), size(300., 50.)); // no ratio: the default's other side
    assert_eq!(size_of("<svg width='80'/>"), size(80., 150.));
    assert_eq!(
        size_of("<svg height='40' viewBox='0 0 40 20'/>"),
        size(80., 40.)
    );
    assert_eq!(size_of("<svg width='1e2' height='5E1'/>"), size(100., 50.)); // SVG's exponents
    assert_eq!(
        size_of("<svg width='1e+02' height='2.5e-1'/>"),
        size(100., 0.25)
    );
    let fractions = size_of("<svg width='0.125' height='+12.75'/>");
    assert!((fractions.width - 0.125).abs() < 1e-6 && (fractions.height - 12.75).abs() < 1e-5);
    assert!(SvgDocument::parse("<html><body>nie svg</body></html>").is_none());
}

#[test]
fn colours_of_the_shapes() {
    let d = doc(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 60">
        <rect x="5" y="5" width="40" height="50" fill="#d32f2f"/>
        <circle cx="75" cy="30" r="20" fill="none" stroke="rgb(25, 118, 210)" stroke-width="6"/>
        <path d="M50 10 L60 50 L40 50 Z" fill="green"/>
        <line x1="0" y1="58" x2="100" y2="58" stroke="#fb0" stroke-width="3"/>
    </svg>"##,
    )
    .unwrap();
    assert!(d.supported());
    let t = draw(&d, 200, 120);
    assert_eq!(at(&t, 40, 60), px(0xd3, 0x2f, 0x2f, 255)); // inside the red rectangle
    assert_eq!(at(&t, 150, 60), px(255, 255, 255, 255)); // the ring's hole: no fill
    assert_eq!(at(&t, 150, 22), px(25, 118, 210, 255)); // the ring
    compare_golden(&t, "colours");
}

#[test]
fn opacities() {
    // fill-opacity on the shape, opacity on its group: multiplied (over white).
    let d = doc(r##"<svg viewBox="0 0 10 10"><g opacity="0.5">
        <rect width="10" height="10" fill="black" fill-opacity="0.5"/></g></svg>"##)
    .unwrap();
    assert!(d.supported());
    assert!((at(&draw(&d, 10, 10), 5, 5).r as i32 - 191).abs() <= 1); // 25 % black over white
    let rgba = doc(
        r##"<svg viewBox="0 0 10 10"><rect width="10" height="10" fill="rgba(0,0,0,0.5)"/></svg>"##,
    )
    .unwrap();
    assert!((at(&draw(&rgba, 10, 10), 5, 5).r as i32 - 128).abs() <= 1);
    let hex =
        doc(r##"<svg viewBox="0 0 10 10"><rect width="10" height="10" fill="#00000080"/></svg>"##)
            .unwrap();
    assert!((at(&draw(&hex, 10, 10), 5, 5).r as i32 - 127).abs() <= 1);
}

#[test]
fn transforms() {
    let d = doc(r##"<svg viewBox="0 0 100 100">
        <g transform="translate(50 50)">
            <rect x="-10" y="-10" width="20" height="20" fill="#7b1fa2" transform="rotate(45)"/>
            <rect x="20" y="-5" width="10" height="10" fill="#00897b" transform="scale(2, 0.5)"/>
        </g>
        <rect x="10" y="70" width="20" height="20" fill="#f57c00" transform="skewX(20)"/>
        <circle cx="0" cy="0" r="8" fill="#455a64" transform="matrix(1 0 0 1 80 80)"/>
        <rect x="70" y="10" width="20" height="20" fill="none" stroke="#c62828" stroke-width="4"
              transform="translate(80 20) scale(2 1) translate(-80 -20)"/>
    </svg>"##)
    .unwrap();
    assert!(d.supported());
    let t = draw(&d, 200, 200);
    assert_eq!(at(&t, 100, 100), px(0x7b, 0x1f, 0xa2, 255)); // the rotated square's centre
    assert_eq!(at(&t, 160, 160), px(0x45, 0x5a, 0x64, 255)); // the circle moved by the matrix
    compare_golden(&t, "transforms");
}

#[test]
fn fitted_as_preserve_aspect_ratio_says() {
    // A 2:1 picture in a square: meet (centred, bands above and below), none (stretched), slice
    // (filling it, cut at the sides), xMinYMin meet (at the top).
    let shapes = r##"<rect width="40" height="20" fill="#1565c0"/><rect x="10" y="5" width="20" height="10" fill="#ffca28"/>"##;
    let with = |par: &str| {
        SvgDocument::parse(&format!(
            "<svg viewBox='0 0 40 20' preserveAspectRatio='{par}'>{shapes}</svg>"
        ))
        .unwrap()
    };
    let meet = draw(&with("xMidYMid meet"), 80, 80);
    assert_eq!(at(&meet, 40, 10), px(255, 255, 255, 255)); // above it
    assert_eq!(at(&meet, 2, 30), px(0x15, 0x65, 0xc0, 255));
    let none = draw(&with("none"), 80, 80);
    assert_eq!(at(&none, 40, 2), px(0x15, 0x65, 0xc0, 255)); // stretched to the top
    let slice = draw(&with("xMidYMid slice"), 80, 80);
    assert_eq!(at(&slice, 40, 40), px(0xff, 0xca, 0x28, 255)); // the middle, enlarged
    assert_eq!(at(&slice, 2, 2), px(0x15, 0x65, 0xc0, 255));
    let top = draw(&with("xMinYMin meet"), 80, 80);
    assert_eq!(at(&top, 40, 2), px(0x15, 0x65, 0xc0, 255));
    assert_eq!(at(&top, 40, 70), px(255, 255, 255, 255));
    compare_golden(&slice, "slice");
}

#[test]
fn inline_style() {
    // Inkscape writes its presentation as style="…".
    let d = doc(r##"<svg viewBox="0 0 20 20"><rect width="20" height="20"
        style="fill:#2e7d32;stroke:none;fill-opacity:1"/></svg>"##)
    .unwrap();
    assert!(d.supported());
    assert_eq!(at(&draw(&d, 20, 20), 10, 10), px(0x2e, 0x7d, 0x32, 255));
}

#[test]
fn not_supported_shows_a_card() {
    let rows: &[(&str, &str, &str)] = &[
        (
            "text",
            "<svg><text x='0' y='10'>Zażółć</text></svg>",
            "text",
        ),
        (
            "gradient",
            "<svg><defs><linearGradient id='g'/></defs><rect width='5' height='5' fill='url(#g)'/></svg>",
            "paint server",
        ),
        (
            "use",
            "<svg><defs><circle id='c' r='2'/></defs><use href='#c'/></svg>",
            "use",
        ),
        (
            "image",
            "<svg><image href='zdjęcie.png' width='5' height='5'/></svg>",
            "external reference",
        ),
        (
            "filter",
            "<svg><rect width='5' height='5' filter='url(#blur)'/></svg>",
            "filter",
        ),
        (
            "css",
            "<svg><style>rect { fill: red }</style><rect width='5' height='5'/></svg>",
            "style",
        ),
        (
            "script",
            "<svg><script>alert(1)</script><rect width='5' height='5'/></svg>",
            "script",
        ),
        (
            "event handler",
            "<svg onload='alert(1)'><rect width='5' height='5'/></svg>",
            "script",
        ),
        (
            "javascript link",
            "<svg><a href='JavaScript:alert(1)'><rect width='5' height='5'/></a></svg>",
            "script",
        ),
        (
            "external reference",
            "<svg><a href='https://example.com'><rect width='5' height='5'/></a><rect width='5' height='5' mask='url(https://example.com/m.svg#m)'/></svg>",
            "external reference",
        ),
        (
            "href outside",
            "<svg><rect href='https://example.com/a.svg' width='5' height='5'/></svg>",
            "external reference",
        ),
        (
            "xlink:href outside",
            "<svg><rect xlink:href='a.svg' width='5' height='5'/></svg>",
            "external reference",
        ),
        (
            "foreignObject",
            "<svg><foreignObject width='5' height='5'><div>x</div></foreignObject></svg>",
            "foreignObject",
        ),
        (
            "script in defs",
            "<svg><defs><script>alert(1)</script></defs></svg>",
            "script",
        ),
        (
            "css in defs",
            "<svg><defs><g><style>rect { fill: red }</style></g></defs></svg>",
            "style",
        ),
        ("unknown element", "<svg><blink/></svg>", "blink"),
        (
            "unknown colour",
            "<svg><rect width='5' height='5' fill='papayawhip-ish'/></svg>",
            "unknown colour",
        ),
        (
            "hex not hex",
            "<svg><rect width='5' height='5' fill='#ggg'/></svg>",
            "unknown colour",
        ),
        (
            "rgb of two",
            "<svg><rect width='5' height='5' fill='rgb(1, 2)'/></svg>",
            "unknown colour",
        ),
        (
            "rgb of five",
            "<svg><rect width='5' height='5' fill='rgba(1, 2, 3, 0.5, 7)'/></svg>",
            "unknown colour",
        ),
        (
            "rgb not closed",
            "<svg><rect width='5' height='5' fill='rgb(10, 20, 30, 1'/></svg>",
            "unknown colour",
        ),
        (
            "rgb of words",
            "<svg><rect width='5' height='5' fill='rgb(red, green, blue)'/></svg>",
            "unknown colour",
        ),
        (
            "transform's name",
            "<svg><rect width='5' height='5' transform='spin(4)'/></svg>",
            "transform",
        ),
        (
            "transform's count",
            "<svg><rect width='5' height='5' transform='rotate(1 2)'/></svg>",
            "transform",
        ),
        (
            "transform's words",
            "<svg><rect width='5' height='5' transform='translate(a)'/></svg>",
            "transform",
        ),
        (
            "transform backwards",
            "<svg><rect width='5' height='5' transform='a)b('/></svg>",
            "transform",
        ),
        (
            "fill-rule unknown",
            "<svg><path d='M0 0h9v9H0z' fill-rule='alternate'/></svg>",
            "fill-rule",
        ),
        (
            "hidden",
            "<svg><rect width='5' height='5' display='none'/></svg>",
            "display",
        ),
        (
            "invisible",
            "<svg><g visibility='hidden'><rect width='5' height='5'/></g></svg>",
            "visibility",
        ),
        (
            "dashes negative",
            "<svg><line x2='5' stroke='red' stroke-dasharray='2 -1'/></svg>",
            "stroke-dasharray",
        ),
        (
            "dashes in units",
            "<svg><line x2='5' stroke='red' stroke-dasharray='2px'/></svg>",
            "stroke-dasharray",
        ),
        (
            "nested svg",
            "<svg><svg x='1'><rect width='5' height='5'/></svg></svg>",
            "nested svg",
        ),
    ];
    for (name, svg, why) in rows {
        let d = SvgDocument::parse(svg).unwrap_or_else(|| panic!("{name}"));
        assert!(!d.supported(), "{name}");
        assert_eq!(d.unsupported(), *why, "{name}");
    }
}

#[test]
fn malformed_and_oversized() {
    // Cut off: the shapes before the mistake, no panic.
    let cut = doc("<svg viewBox='0 0 10 10'><rect width='10' height='10' fill='red'/><circle r='")
        .unwrap();
    assert!(cut.supported());
    assert_eq!(at(&draw(&cut, 10, 10), 5, 5), px(255, 0, 0, 255));
    // A broken transform or colour stays the card's, never a guess.
    assert!(
        !doc("<svg><rect width='5' height='5' transform='rotate(4'/></svg>")
            .unwrap()
            .supported()
    );
    assert!(
        !doc("<svg><rect width='5' height='5' fill='#12'/></svg>")
            .unwrap()
            .supported()
    );
    // Larger than the bound: nothing.
    assert!(SvgDocument::parse(&" ".repeat(SvgDocument::MAX_SVG_BYTES + 1)).is_none());
    let mut largest = String::from("<svg/>");
    largest.extend(std::iter::repeat_n(
        ' ',
        SvgDocument::MAX_SVG_BYTES - largest.len(),
    ));
    assert!(SvgDocument::parse(&largest).is_some()); // at the bound: read
    // More path data than the bound: a part would be a wrong picture.
    let mut many = String::from("<svg viewBox='0 0 10 10'><path fill='red' d='M0 0");
    for _ in 0..=SvgDocument::MAX_PATH_COMMANDS / 2 {
        many += " L1 1";
    }
    let too_many = doc(&(many + "'/><rect width='10' height='10'/></svg>")).unwrap();
    assert!(!too_many.supported());
    assert_eq!(too_many.unsupported(), "too many path commands");
    let mut at_the_bound = String::from("<svg><path fill='red' d='M0 0 L1 1");
    at_the_bound.extend(std::iter::repeat_n(
        ' ',
        2 * SvgDocument::MAX_PATH_COMMANDS - "M0 0 L1 1".len(),
    ));
    assert!(doc(&(at_the_bound + "'/></svg>")).unwrap().supported());
    let mut many_points = String::from("<svg><polyline stroke='red' points='"); // points count too
    for _ in 0..=SvgDocument::MAX_PATH_COMMANDS {
        many_points += "1,1 ";
    }
    assert!(!doc(&(many_points + "'/></svg>")).unwrap().supported());
    // Drawn into an empty box: nothing to draw, no panic.
    assert!(
        doc("<svg viewBox='0 0 10 10'><rect width='10' height='10'/></svg>")
            .unwrap()
            .paint(Rect::default())
            .is_empty()
    );
}

#[test]
fn colour_values() {
    let rows: &[(&str, &str, (i32, i32, i32))] = &[
        ("keyword", "teal", (0, 0x80, 0x80)),
        ("keyword in capitals", "ORANGE", (255, 0xa5, 0)),
        ("hex in capitals", "#1E88E5", (0x1e, 0x88, 0xe5)),
        ("short hex", " #f80 ", (255, 0x88, 0)),
        ("short hex with alpha", "#00f8", (119, 119, 255)), // 0x88 of blue over white
        ("percentages", "rgb(100%, 0%, 50%)", (255, 0, 128)),
        ("rgba opaque", "rgba(0 0 255 1)", (0, 0, 255)),
        ("out of range", "rgb(300, -20, 128)", (255, 0, 128)),
        ("currentColor", "currentColor", (0, 0, 0)),
        ("none", "none", (255, 255, 255)),
        ("transparent", "transparent", (255, 255, 255)),
    ];
    for (name, fill, (r, g, b)) in rows {
        let d = doc(&format!(
            "<svg viewBox='0 0 4 4'><rect width='4' height='4' fill='{fill}'/></svg>"
        ))
        .unwrap();
        assert!(d.supported(), "{name}");
        let p = at(&draw(&d, 4, 4), 2, 2);
        assert!(
            (p.r as i32 - r).abs() <= 1
                && (p.g as i32 - g).abs() <= 1
                && (p.b as i32 - b).abs() <= 1,
            "{name}: {p:?}"
        );
    }
}

/// Each transform function, as a point of the shape's own units lands in the viewBox's.
#[test]
fn each_transform_function() {
    let transform_of = |t: &str| {
        doc(&format!(
            "<svg><rect width='1' height='1' transform='{t}'/></svg>"
        ))
        .unwrap()
        .shapes()[0]
            .transform
    };
    assert!(near(
        transform_of("skewX(45)").apply(pt(0., 10.)),
        pt(10., 10.)
    ));
    assert!(near(
        transform_of("skewX(45)").apply(pt(10., 0.)),
        pt(10., 0.)
    ));
    assert!(near(
        transform_of("skewY(45)").apply(pt(10., 0.)),
        pt(10., 10.)
    ));
    assert!(near(
        transform_of("skewY(45)").apply(pt(0., 10.)),
        pt(0., 10.)
    ));
    assert!(near(
        transform_of("rotate(90 5 5)").apply(pt(10., 5.)),
        pt(5., 10.)
    )); // about (5, 5)
    assert!(near(
        transform_of("rotate(90 5 5)").apply(pt(10., 10.)),
        pt(0., 10.)
    ));
    assert!(near(
        transform_of("rotate(90)").apply(pt(10., 0.)),
        pt(0., 10.)
    ));
    assert!(near(
        transform_of("translate(3)").apply(pt(1., 1.)),
        pt(4., 1.)
    )); // ty 0
    assert!(near(transform_of("scale(2)").apply(pt(1., 1.)), pt(2., 2.))); // sy = sx
    assert!(near(
        transform_of(" translate(1, 2) , scale(3) ").apply(pt(1., 1.)),
        pt(4., 5.)
    ));
    // Two general matrices: the shape's, then its group's.
    let matrices = doc("<svg><g transform='matrix(2 0 1 3 7 8)'><rect width='1' height='1' transform='matrix(1 2 3 4 5 6)'/></g></svg>").unwrap();
    assert!(near(
        matrices.shapes()[0].transform.apply(pt(1., 1.)),
        pt(37., 44.)
    ));
    assert!(near(
        matrices.shapes()[0].transform.apply(pt(2., -1.)),
        pt(21., 26.)
    ));
    // A group's transform, then the shape's own.
    let nested = doc("<svg><g transform='translate(10 0)'><rect width='1' height='1' transform='scale(2)'/></g></svg>").unwrap();
    assert!(near(
        nested.shapes()[0].transform.apply(pt(1., 1.)),
        pt(12., 2.)
    ));
}

#[test]
fn stroke_styles() {
    assert_eq!(style_of("stroke-linecap='round'").cap, LineCap::Round);
    assert_eq!(style_of("stroke-linecap='square'").cap, LineCap::Square);
    assert_eq!(style_of("stroke-linecap='butt'").cap, LineCap::Butt);
    assert_eq!(style_of("stroke-linejoin='round'").join, LineJoin::Round);
    assert_eq!(style_of("stroke-linejoin='bevel'").join, LineJoin::Bevel);
    assert_eq!(style_of("stroke-linejoin='miter'").join, LineJoin::Miter);
    assert_eq!(style_of("stroke-miterlimit='8'").miter_limit, 8.0);
    assert_eq!(style_of("stroke-miterlimit='0.5'").miter_limit, 1.0); // SVG's least
    assert_eq!(style_of("stroke-width='3'").width, 3.0);
    assert_eq!(
        style_of("stroke-dasharray='4 2' stroke-dashoffset='1'").dashes,
        vec![4., 2.]
    );
    assert_eq!(style_of("stroke-dashoffset='1'").dash_offset, 1.0);
    assert_eq!(style_of("stroke-dashoffset='bad'").dash_offset, 0.0);
    assert_eq!(style_of("stroke-dasharray='2 0'").dashes, vec![2., 0.]); // a zero length is one
    assert_eq!(style_of("stroke-dasharray='3'").dashes, vec![3., 3.]); // odd: repeated
    assert_eq!(
        style_of("stroke-dasharray='1 2 3'").dashes,
        vec![1., 2., 3., 1., 2., 3.]
    );
    assert!(style_of("stroke-dasharray='none'").dashes.is_empty());
    assert!(
        style_of("stroke-dasharray='4' style='stroke-dasharray: none'")
            .dashes
            .is_empty()
    ); // style after
    // A dashed line draws less of itself than a solid one.
    let dashed = painted(
        "<line x1='0' y1='10' x2='20' y2='10' stroke='black' stroke-width='2' stroke-dasharray='2'/>",
    );
    assert_eq!(dashed.len(), 1);
    assert!(dashed[0].contour_ends.len() > 1);
}

/// Only what an <img> shows becomes a shape or a primitive.
#[test]
fn only_what_is_drawn() {
    assert_eq!(
        painted("<rect width='10' height='10' fill='red'/>").len(),
        1
    ); // no stroke
    assert_eq!(
        painted("<rect width='10' height='10' fill='red' stroke='blue'/>").len(),
        2
    );
    let shapes = |s: &str| doc(s).unwrap().shapes().len();
    assert_eq!(
        shapes(
            "<svg><rect width='10' height='10' fill='none' stroke='red' stroke-width='0'/></svg>"
        ),
        0
    );
    assert_eq!(
        shapes(
            "<svg><rect width='10' height='10' fill='none' stroke='red' stroke-width='-3'/></svg>"
        ),
        0
    );
    assert_eq!(shapes("<svg><path d='' fill='red'/></svg>"), 0);
    assert_eq!(shapes("<svg><polygon fill='red'/></svg>"), 0); // no points
    assert!(painted("<path d='M5 5' fill='red'/>").is_empty()); // a point: nothing to fill
    assert!(
        !doc("<svg><line x2='5' stroke='red'/></svg>")
            .unwrap()
            .shapes()[0]
            .filled
    ); // no inside
    // What <defs>, <title> and <desc> hold is not drawn; the rest is.
    let d = doc(r##"<svg viewBox="0 0 10 10"><title>Mapa</title><desc>Opis</desc><defs/>
        <defs><circle r="5" fill="blue"/><g><circle r="5" fill="blue"></circle></g></defs><metadata><x/></metadata>
        <rect width="10" height="10" fill="red"><title>Kwadrat</title></rect></svg>"##)
    .unwrap();
    assert!(d.supported());
    assert_eq!(d.shapes().len(), 1);
    // Inside <defs>, the depth counted: what the <svg> sets still reaches the shapes after it.
    let inherited = doc(
        "<svg viewBox='0 0 4 4' fill='blue'><defs><g></g></defs><rect width='4' height='4'/></svg>",
    )
    .unwrap();
    assert_eq!(at(&draw(&inherited, 4, 4), 2, 2), px(0, 0, 255, 255));
    // An unreadable opacity is none (1), as a browser ignores it.
    let opaque =
        doc("<svg viewBox='0 0 4 4'><rect width='4' height='4' fill='black' opacity='bad'/></svg>")
            .unwrap();
    assert_eq!(at(&draw(&opaque, 4, 4), 2, 2), px(0, 0, 0, 255));
}

#[test]
fn size_edge_cases() {
    // An empty size draws nothing; a negative one is no size.
    let empty = doc("<svg width='0' height='0'><rect width='5' height='5'/></svg>").unwrap();
    assert_eq!(empty.size(), size(0., 0.));
    assert!(empty.paint(Rect::from_xywh(0., 0., 10., 10.)).is_empty());
    assert_eq!(
        doc("<svg width='-5' height='10' viewBox='0 0 20 10'/>")
            .unwrap()
            .size(),
        size(20., 10.)
    );
    // A viewBox without a size, or unreadable, is none: 300 × 150 user units.
    assert_eq!(
        doc("<svg viewBox='0 0 0 10'/>").unwrap().size(),
        size(300., 150.)
    );
    assert_eq!(
        doc("<svg viewBox='0 0 10 0'/>").unwrap().size(),
        size(300., 150.)
    );
    assert_eq!(
        doc("<svg viewBox='0 0 10'/>").unwrap().view_box(),
        Rect::from_xywh(0., 0., 300., 150.)
    );
    assert_eq!(
        doc("<svg viewBox='0 0 1 1'/>").unwrap().size(),
        size(1., 1.)
    );
    let unreadable = doc(
        "<svg width='10' height='10' viewBox='oops'><rect width='5' height='5' fill='red'/></svg>",
    )
    .unwrap();
    assert_eq!(unreadable.view_box(), Rect::from_xywh(0., 0., 10., 10.));
    let t = draw(&unreadable, 10, 10);
    assert_eq!(at(&t, 2, 2), px(255, 0, 0, 255));
    assert_eq!(at(&t, 7, 7), px(255, 255, 255, 255));
}

/// A viewBox not at the origin: its top-left at the box's.
#[test]
fn view_box_placement() {
    let d = doc(
        "<svg viewBox='10 10 20 20'><rect x='10' y='10' width='10' height='10' fill='red'/></svg>",
    )
    .unwrap();
    let t = draw(&d, 40, 40);
    assert_eq!(at(&t, 4, 4), px(255, 0, 0, 255));
    assert_eq!(at(&t, 30, 30), px(255, 255, 255, 255));
}

/// The XML subset of the reader icons share: declarations, comments, spaces around '=', and where
/// malformed input stops it.
#[test]
fn shared_reader() {
    let d = doc(r##"<?xml version="1.0" encoding="UTF-8"?>
        <!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
        <!-- Zażółć --><svg viewBox="0 0 10 10"><!--> <rect width='1' height='1'/> -->
        <rect width = "10"
              height='10' fill="red"/></svg>"##)
    .unwrap();
    assert!(d.supported());
    assert_eq!(d.shapes().len(), 1);
    assert_eq!(
        d.shapes()[0].path.bounds(),
        Rect::from_xywh(0., 0., 10., 10.)
    );
    let shapes = |s: &str| doc(s).unwrap().shapes().len();
    // A comment never ended: the rest is not read.
    assert_eq!(shapes("<svg><!----><rect width='1' height='1'/></svg>"), 1); // empty
    assert_eq!(
        shapes("<svg><rect width='1' height='1'/><!-- nigdy <rect width='2' height='2'/>"),
        1
    );
    assert_eq!(
        shapes("<svg><rect width='1' height='1'/><!DOCTYPE <rect width='2' height='2'/>"),
        1
    );
    // Malformed tags stop the reading: no name, an unquoted value, a key alone, an end missing.
    assert!(doc("< svg/>").is_none());
    assert_eq!(
        shapes("<svg><rect width=10 height='10'/><rect width='2' height='2'/></svg>"),
        0
    );
    assert_eq!(shapes("<svg><rect hidden width='2' height='2'/></svg>"), 0);
    assert_eq!(shapes("<svg><rect width='2' height='2'"), 0);
    assert_eq!(shapes("<svg><rect width='2' height='2' /"), 0);
    assert!(doc("<svg/><").unwrap().supported());
    // An icon without a readable size: 24 on that side.
    assert_eq!(
        VectorIcon::parse_svg("<svg width='0' height='16'><path d='M0 0h1v1z'/></svg>")
            .unwrap()
            .view_box(),
        Rect::from_xywh(0., 0., 24., 16.)
    );
    assert_eq!(
        VectorIcon::parse_svg("<svg width='0.5' height='1'><path d='M0 0h1v1z'/></svg>")
            .unwrap()
            .view_box(),
        Rect::from_xywh(0., 0., 0.5, 1.)
    );
}

/// Each basic shape as the path it is.
#[test]
fn basic_shapes_as_paths() {
    let same = |shape: &str, path: &str| {
        let (a, b) = (painted(shape), painted(path));
        assert!(!a.is_empty() && a == b, "{shape} ≠ {path}");
    };
    same(
        "<polygon points='2,2 18,2 18,18' fill='red'/>",
        "<path d='M2 2 L18 2 L18 18 Z' fill='red'/>",
    );
    same(
        "<polyline points='2,2 18,2 18,18' fill='none' stroke='red' stroke-width='2'/>",
        "<path d='M2 2 L18 2 L18 18' fill='none' stroke='red' stroke-width='2'/>",
    );
    same(
        "<polyline points='2,2 18,2 18' fill='none' stroke='red'/>", // an odd number: the last left out
        "<path d='M2 2 L18 2' fill='none' stroke='red'/>",
    );
    same(
        "<rect width='20' height='10' rx='3' fill='red'/>",
        "<rect width='20' height='10' rx='3' ry='3' fill='red'/>",
    );
    same(
        "<rect width='20' height='10' ry='3' fill='red'/>",
        "<rect width='20' height='10' rx='3' ry='3' fill='red'/>",
    );
    same(
        "<rect width='20' height='10' rx='0.5' fill='red'/>",
        "<rect width='20' height='10' rx='0.5' ry='0.5' fill='red'/>",
    );
    same(
        "<rect width='20' height='10' rx='3' ry='0' fill='red'/>",
        "<rect width='20' height='10' fill='red'/>",
    );
    assert!(
        doc("<svg><polygon points='' fill='red'/></svg>")
            .unwrap()
            .shapes()
            .is_empty()
    );
    // A long polyline (a GPS track): every point, none left out.
    let mut track = String::from("<polyline fill='none' stroke='red' points='");
    for i in 0..30000 {
        track += if i == 29999 { "19,19" } else { "1,1 " };
    }
    let drawn = painted(&(track + "'/>"));
    assert_eq!(drawn.len(), 1);
    assert!(drawn[0].bounds.right() > 19.);
    same(
        "<ellipse cx='10' cy='10' rx='4' ry='4' fill='red'/>",
        "<circle cx='10' cy='10' r='4' fill='red'/>",
    );
}

#[test]
fn fill_rule() {
    // A 20 × 20 square with a square inside it wound the same way: under even-odd its middle is a
    // hole, under non-zero (SVG's initial value) filled. The rule as an attribute, in style, or
    // inherited from a group; a stroke is always filled non-zero.
    use FillRule::*;
    let rows: &[(&str, &str, FillRule)] = &[
        (
            "initial",
            "<path d='M0 0h20v20H0z M5 5h10v10H5z' fill='black'/>",
            NonZero,
        ),
        (
            "nonzero",
            "<path d='M0 0h20v20H0z M5 5h10v10H5z' fill='black' fill-rule='nonzero'/>",
            NonZero,
        ),
        (
            "evenodd",
            "<path d='M0 0h20v20H0z M5 5h10v10H5z' fill='black' fill-rule='evenodd'/>",
            EvenOdd,
        ),
        (
            "in style",
            "<path d='M0 0h20v20H0z M5 5h10v10H5z' style='fill: black; fill-rule: evenodd'/>",
            EvenOdd,
        ),
        (
            "inherited",
            "<g fill-rule='evenodd'><path d='M0 0h20v20H0z M5 5h10v10H5z' fill='black'/></g>",
            EvenOdd,
        ),
        (
            "inherited, then nonzero",
            "<g fill-rule='evenodd'><path d='M0 0h20v20H0z M5 5h10v10H5z' fill='black' fill-rule='nonzero'/></g>",
            NonZero,
        ),
    ];
    for (name, svg, rule) in rows {
        let d = doc(&format!("<svg viewBox='0 0 20 20'>{svg}</svg>")).unwrap();
        assert!(d.supported(), "{name}");
        let p = d.paint(Rect::from_xywh(0., 0., 20., 20.));
        assert_eq!(p.len(), 1, "{name}");
        assert_eq!(p[0].fill_rule, *rule, "{name}");
        let t = draw(&d, 20, 20);
        let middle = if *rule == EvenOdd {
            px(255, 255, 255, 255)
        } else {
            px(0, 0, 0, 255)
        };
        assert_eq!(at(&t, 10, 10), middle, "{name}");
        assert_eq!(at(&t, 2, 10), px(0, 0, 0, 255), "{name}");
    }
    // A stroke stays non-zero: its outline's overlaps add nothing.
    let stroked = doc("<svg viewBox='0 0 20 20' fill-rule='evenodd'><path d='M2 2h16v16H2z' fill='none' stroke='black' stroke-width='4'/></svg>").unwrap();
    assert_eq!(
        stroked.paint(Rect::from_xywh(0., 0., 20., 20.))[0].fill_rule,
        NonZero
    );
}

/// A pentagram as one self-crossing contour and a ring as one path of two same-direction circles,
/// both even-odd: their middles holes.
#[test]
fn even_odd_golden() {
    let d = doc(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 60" fill-rule="evenodd">
        <path d="M30 4 L45.3 51 L5.3 22 L54.7 22 L14.7 51 Z" fill="#c62828"/>
        <path d="M90 6 a24 24 0 1 0 0.01 0 Z M90 18 a12 12 0 1 0 0.01 0 Z" fill="#1565c0"/>
    </svg>"##,
    )
    .unwrap();
    assert!(d.supported());
    let t = draw(&d, 240, 120);
    assert_eq!(at(&t, 60, 64), px(255, 255, 255, 255)); // the pentagram's middle
    assert_eq!(at(&t, 180, 60), px(255, 255, 255, 255)); // the ring's hole
    assert_eq!(at(&t, 180, 24), px(0x15, 0x65, 0xc0, 255));
    compare_golden(&t, "evenodd");
}
