//! Colour glyphs: `COLR` version 0 layers and version 1 paint graphs (a solid fill, a linear
//! gradient) painted from tests/data/atrament-color-test.ttf (made by make-color-fonts.py: a
//! 800-unit square at the origin, a 1000-unit em, palette red, blue, translucent green), placed
//! as the outline would be; a colour glyph going into the atlas's Color pages; a face without
//! colour glyphs untouched. `ATRAMENT_CBDT_FONT` names a `CBDT` font (Noto Color Emoji) for the
//! bitmap path; without it that test only says it was skipped.

mod support;

use atrament_scene::{Atlas, AtlasKind};

const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
use atrament_text::*;
use support::BundledFonts;

fn color_font() -> (FontCollection, FaceId) {
    let mut fonts = FontCollection::new();
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/atrament-color-test.ttf");
    let faces = fonts.add_font_file(path);
    assert_eq!(faces.len(), 1);
    (fonts, faces[0])
}

/// The pixel at (x, y) relative to the pen: RGBA, premultiplied.
fn pixel(b: &ColorBitmap, x: i32, y: i32) -> [u8; 4] {
    let (px, py) = (x - b.left, y - b.top);
    assert!(
        px >= 0 && py >= 0 && px < b.width && py < b.height,
        "({x}, {y}) outside {b:?}"
    );
    let i = ((py * b.width + px) * 4) as usize;
    [b.rgba[i], b.rgba[i + 1], b.rgba[i + 2], b.rgba[i + 3]]
}

fn glyph_of(fonts: &FontCollection, face: FaceId, c: char) -> u32 {
    fonts.nominal_glyph(face, c).expect("mapped")
}

#[test]
fn the_face_has_colour_glyphs() {
    let (fonts, face) = color_font();
    assert!(fonts.has_color_glyphs(face));
    let bundled = BundledFonts::new();
    assert!(!bundled.fonts.has_color_glyphs(bundled.inter_regular));
    // A plain glyph of a plain face has no colour version.
    let a = bundled
        .fonts
        .nominal_glyph(bundled.inter_regular, 'ą')
        .unwrap();
    assert!(
        rasterize_color_glyph(&bundled.fonts, bundled.inter_regular, a, 32.0, 0.0, BLACK).is_none()
    );
    // Nor the space of the colour face.
    let space = glyph_of(&fonts, face, ' ');
    assert!(rasterize_color_glyph(&fonts, face, space, 32.0, 0.0, BLACK).is_none());
}

#[test]
fn a_solid_fill_where_the_outline_is() {
    let (fonts, face) = color_font();
    let solid = glyph_of(&fonts, face, 'A');
    let b = rasterize_color_glyph(&fonts, face, solid, 100.0, 0.0, BLACK).unwrap();
    // The square: 0–80 px right of the pen, 80 px up from the baseline.
    let outline = rasterize_glyph(&fonts, face, solid, 100.0, 0.0);
    assert!(b.left <= outline.left && b.top <= outline.top);
    assert!(b.left + b.width >= outline.left + outline.width);
    assert!(b.top + b.height >= outline.top + outline.height);
    assert_eq!(pixel(&b, 40, -40), [255, 0, 0, 255]);
    assert_eq!(pixel(&b, 1, -79), [255, 0, 0, 255]);
    assert_eq!(pixel(&b, 78, -1), [255, 0, 0, 255]);
    // Outside: transparent.
    assert_eq!(pixel(&b, b.left, b.top), [0; 4]);
    assert_eq!(pixel(&b, 80, -40)[3], 0);
    // The edge's coverage: a half-covered column with the subpixel offset.
    let half = rasterize_color_glyph(&fonts, face, solid, 100.0, 0.5, BLACK).unwrap();
    let edge = pixel(&half, 0, -40);
    assert!((120..=135).contains(&edge[3]), "{edge:?}");
    assert_eq!(edge[0], edge[3], "premultiplied red");
}

#[test]
fn a_linear_gradient_from_red_to_blue() {
    let (fonts, face) = color_font();
    let g = glyph_of(&fonts, face, 'B');
    let b = rasterize_color_glyph(&fonts, face, g, 100.0, 0.0, BLACK).unwrap();
    let left = pixel(&b, 0, -40);
    let middle = pixel(&b, 40, -40);
    let right = pixel(&b, 79, -40);
    assert!(left[0] > 250 && left[2] < 5, "{left:?}");
    assert!(right[2] > 250 && right[0] < 5, "{right:?}");
    assert!(
        (120..=135).contains(&middle[0]) && (120..=135).contains(&middle[2]),
        "{middle:?}"
    );
    assert_eq!(middle[3], 255);
    // The same at every height (the gradient runs along x).
    assert_eq!(pixel(&b, 40, -2), middle);
    assert_eq!(pixel(&b, 40, -78), middle);
}

#[test]
fn version_0_layers_in_order() {
    let (fonts, face) = color_font();
    let g = glyph_of(&fonts, face, 'C');
    let b = rasterize_color_glyph(&fonts, face, g, 100.0, 0.0, BLACK).unwrap();
    // Blue square, the red inner square (20–60 px) over it.
    assert_eq!(pixel(&b, 10, -10), [0, 0, 255, 255]);
    assert_eq!(pixel(&b, 40, -40), [255, 0, 0, 255]);
    assert_eq!(pixel(&b, 70, -70), [0, 0, 255, 255]);
}

#[test]
fn colour_glyphs_go_into_colour_tiles() {
    let (fonts, face) = color_font();
    let solid = glyph_of(&fonts, face, 'A');
    let mut system = TextSystem::new(fonts);
    let mut atlas = Atlas::new(1024);
    let image = system.glyph(&mut atlas, face, solid, 50.0, 0).unwrap();
    assert!(image.color);
    assert_eq!(image.tile.kind, AtlasKind::Color);
    assert!(
        image.tile.width >= 40 && image.tile.height >= 40,
        "{image:?}"
    );
    // Again: the same tile and placement.
    assert_eq!(system.glyph(&mut atlas, face, solid, 50.0, 0), Some(image));
    // A plain face's glyph: Alpha, as before.
    let bundled = BundledFonts::new();
    let a = bundled
        .fonts
        .nominal_glyph(bundled.inter_regular, 'ż')
        .unwrap();
    let mut plain = TextSystem::new(bundled.fonts);
    let image = plain
        .glyph(&mut atlas, bundled.inter_regular, a, 16.0, 0)
        .unwrap();
    assert!(!image.color);
    assert_eq!(image.tile.kind, AtlasKind::Alpha);
}

#[test]
fn cbdt_bitmaps_scaled_to_the_size() {
    let Ok(path) = std::env::var("ATRAMENT_CBDT_FONT") else {
        eprintln!("skipped: ATRAMENT_CBDT_FONT names no CBDT font");
        return;
    };
    let mut fonts = FontCollection::new();
    let faces = fonts.add_font_file(&path);
    assert_eq!(faces.len(), 1, "{path}");
    let face = faces[0];
    assert!(fonts.has_color_glyphs(face));
    // 😀: yellow, at 32 px about 32 px wide, above the baseline.
    let g = fonts.nominal_glyph(face, '😀').expect("😀 mapped");
    let b = rasterize_color_glyph(&fonts, face, g, 32.0, 0.0, BLACK).unwrap();
    assert!(
        (28..=42).contains(&b.width) && (28..=42).contains(&b.height),
        "{}×{}",
        b.width,
        b.height
    );
    assert!(
        b.top < -20 && b.top + b.height > -8,
        "{} {}",
        b.top,
        b.height
    );
    let mid = pixel(&b, b.left + b.width / 2, b.top + b.height / 4);
    assert!(
        mid[3] > 200 && mid[0] > 180 && mid[1] > 120 && mid[2] < 100,
        "{mid:?}"
    );
    // Premultiplied everywhere.
    assert!(
        b.rgba
            .chunks(4)
            .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3])
    );
}

/// The foreground colour (palette index 0xFFFF) is the text's: 'D' paints the inner square in it
/// over a blue square. Such a glyph has a tile per colour; one that does not use it ('A') shares
/// its tile whatever the text's colour.
#[test]
fn the_foreground_is_the_texts_colour() {
    let (fonts, face) = color_font();
    let g = glyph_of(&fonts, face, 'D');
    let green = [0.0, 0.5, 0.0, 1.0];
    let b = rasterize_color_glyph(&fonts, face, g, 100.0, 0.0, green).unwrap();
    assert!(b.uses_foreground);
    assert_eq!(pixel(&b, 10, -10), [0, 0, 255, 255]);
    assert_eq!(pixel(&b, 40, -40), [0, 128, 0, 255]);
    // Half transparent: over the blue square.
    let b = rasterize_color_glyph(&fonts, face, g, 100.0, 0.0, [1.0, 0.0, 0.0, 0.5]).unwrap();
    assert_eq!(pixel(&b, 40, -40), [128, 0, 128, 255]);
    let solid = glyph_of(&fonts, face, 'A');
    assert!(
        !rasterize_color_glyph(&fonts, face, solid, 100.0, 0.0, green)
            .unwrap()
            .uses_foreground
    );

    let mut system = TextSystem::new(fonts);
    let mut atlas = Atlas::new(1024);
    let red = atrament_base::rgb(0xff0000);
    let blue = atrament_base::rgb(0x0000ff);
    let in_red = system.glyph_in(&mut atlas, face, g, 50.0, 0, red).unwrap();
    let in_blue = system.glyph_in(&mut atlas, face, g, 50.0, 0, blue).unwrap();
    assert_ne!(in_red.tile, in_blue.tile, "a tile per colour");
    assert_eq!(
        system.glyph_in(&mut atlas, face, g, 50.0, 0, red),
        Some(in_red)
    );
    let solid_red = system
        .glyph_in(&mut atlas, face, solid, 50.0, 0, red)
        .unwrap();
    let solid_blue = system
        .glyph_in(&mut atlas, face, solid, 50.0, 0, blue)
        .unwrap();
    assert_eq!(solid_red, solid_blue, "one tile for every colour");
}
