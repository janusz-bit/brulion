//! tst_atrament_text_glyphs ported: glyph bitmaps from the fonts' outlines, the atlas cache of
//! tiles, and the generational cache of paragraph layouts. The C++ test's TextSystems share one
//! FontCollection through a shared_ptr; a Rust TextSystem owns its collection (`fonts_mut()` adds
//! faces), so a second system gets a second collection of the same fonts.

mod support;

use std::sync::Arc;

use atrament_scene::{Atlas, AtlasKind};
use atrament_text::*;
use support::{BundledFonts, load_face, read_font};

fn glyph_for(fonts: &FontCollection, face: FaceId, c: char) -> u32 {
    fonts.nominal_glyph(face, c).unwrap_or(0)
}

fn coverage_sum(b: &GlyphBitmap) -> f64 {
    b.coverage.iter().map(|&c| c as f64).sum::<f64>() / 255.0
}

fn run(length: usize, face: FaceId, size: f32, style: u32) -> FontRun {
    FontRun {
        length,
        face,
        font_size: size,
        style_index: style,
        ..Default::default()
    }
}

fn wrap(width: f32) -> ParagraphStyle {
    ParagraphStyle {
        wrap_width: Some(width),
        ..Default::default()
    }
}

fn system() -> (TextSystem, BundledFonts) {
    let b = BundledFonts::new();
    assert!(b.all_loaded());
    (TextSystem::new(BundledFonts::new().fonts), b)
}

#[test]
fn capital_a() {
    let b = BundledFonts::new();
    let fonts = &b.fonts;
    for size in [16.0f32, 32.0, 13.5] {
        let a = glyph_for(fonts, b.inter_regular, 'A');
        assert_ne!(a, 0);
        let g = rasterize_glyph(fonts, b.inter_regular, a, size, 0.0);
        assert!(g.width > 0 && g.height > 0);
        assert_eq!(g.coverage.len(), g.width as usize * g.height as usize);
        // Inter's A: cap height 1490/2048 em, advance 1413/2048 em, on the baseline.
        let cap = 1490.0 / 2048.0 * size;
        assert!(
            (g.height as f32 - cap).abs() <= 1.5,
            "height {}, cap {cap}",
            g.height
        );
        assert!(g.width >= (size * 0.55) as i32 && g.width <= (size * 0.75) as i32 + 1);
        assert!((-g.top as f32 - cap).abs() <= 1.0);
        assert!(g.top + g.height >= 0 && g.top + g.height <= 1); // the baseline at the bottom
        assert!(g.left >= -1 && g.left <= 1);
        // Fully covered pixels inside the strokes, empty ones in the corners.
        assert_eq!(*g.coverage.iter().max().unwrap(), 255);
        assert_eq!(g.coverage[0], 0); // top-left: outside the A
        assert_eq!(g.coverage[g.width as usize - 1], 0); // top-right too
    }
}

#[test]
fn space() {
    let b = BundledFonts::new();
    let space = glyph_for(&b.fonts, b.inter_regular, ' ');
    assert_ne!(space, 0);
    let g = rasterize_glyph(&b.fonts, b.inter_regular, space, 16.0, 0.0);
    assert_eq!((g.width, g.height), (0, 0));
    assert!(g.coverage.is_empty());
}

#[test]
fn subpixel_variants() {
    let b = BundledFonts::new();
    let l = glyph_for(&b.fonts, b.inter_regular, 'l');
    let variants: Vec<GlyphBitmap> = (0..4)
        .map(|i| rasterize_glyph(&b.fonts, b.inter_regular, l, 16.0, i as f32 / 4.0))
        .collect();
    for i in 0..4 {
        for j in i + 1..4 {
            assert!(
                variants[i].coverage != variants[j].coverage
                    || variants[i].left != variants[j].left,
                "{i} and {j}"
            );
        }
        // The same amount of ink, moved.
        assert!((coverage_sum(&variants[i]) - coverage_sum(&variants[0])).abs() < 0.5);
    }
    // A shift by a quarter moves the ink's centre by a quarter of a pixel (give or take what
    // sampling a 1.3 px stem in whole pixels moves it).
    let centre = |g: &GlyphBitmap| {
        let (mut sum, mut moment) = (0.0, 0.0);
        for y in 0..g.height {
            for x in 0..g.width {
                let c = g.coverage[(y * g.width + x) as usize] as f64;
                sum += c;
                moment += c * ((x + g.left) as f64 + 0.5);
            }
        }
        moment / sum
    };
    for (i, v) in variants.iter().enumerate().skip(1) {
        assert!((centre(v) - centre(&variants[0]) - i as f64 * 0.25).abs() < 0.1);
    }
}

#[test]
fn coverage_scales() {
    let b = BundledFonts::new();
    for c in ['A', 'ż', '@', 'Ł'] {
        let g = glyph_for(&b.fonts, b.inter_regular, c);
        let sum = |size| coverage_sum(&rasterize_glyph(&b.fonts, b.inter_regular, g, size, 0.0));
        let (s16, s32, s64) = (sum(16.0), sum(32.0), sum(64.0));
        assert!((s32 / s16 - 4.0).abs() < 0.4, "{c}: {}", s32 / s16);
        assert!((s64 / s16 - 16.0).abs() < 1.6, "{c}: {}", s64 / s16);
    }
}

#[test]
fn other_outlines() {
    let b = BundledFonts::new();
    let fonts = &b.fonts;
    // CFF outlines (cubic curves) of Brulion Math.
    let sup = glyph_for(fonts, b.math, '\u{2A06}');
    assert_ne!(sup, 0);
    let math = rasterize_glyph(fonts, b.math, sup, 24.0, 0.0);
    assert!(math.width > 5 && math.height > 5);
    assert!(coverage_sum(&math) > 10.0);
    // Monochrome emoji outlines.
    let thumb = glyph_for(fonts, b.emoji, '👍');
    let emoji = rasterize_glyph(fonts, b.emoji, thumb, 24.0, 0.5);
    assert!(emoji.width > 10 && emoji.height > 10);
    assert!(coverage_sum(&emoji) > 50.0);
    // Literata's italic ż, with its descender-free dot above.
    let z = glyph_for(fonts, b.literata_italic, 'ż');
    let italic = rasterize_glyph(fonts, b.literata_italic, z, 20.0, 0.0);
    assert!(italic.height > 8 && -italic.top > 8);
}

#[test]
fn invalid_input() {
    let b = BundledFonts::new();
    let fonts = &b.fonts;
    let a = glyph_for(fonts, b.inter_regular, 'A');
    let width = |face, glyph, size, offset| rasterize_glyph(fonts, face, glyph, size, offset).width;
    assert_eq!(width(NO_FACE, a, 16.0, 0.0), 0);
    assert_eq!(width(b.inter_regular, a, 0.0, 0.0), 0);
    assert_eq!(width(b.inter_regular, a, -3.0, 0.0), 0);
    assert_eq!(width(b.inter_regular, a, f32::NAN, 0.0), 0);
    assert_eq!(width(b.inter_regular, a, 1e9, 0.0), 0);
    assert_eq!(width(b.inter_regular, a, 16.0, f32::NAN), 0);
    assert_eq!(width(b.inter_regular, 999_999, 16.0, 0.0), 0); // no such glyph
    // .notdef has an outline (a box) in Inter.
    assert!(width(b.inter_regular, 0, 16.0, 0.0) > 0);
    // Tiny sizes still give at most a few pixels.
    let tiny = rasterize_glyph(fonts, b.inter_regular, a, 0.5, 0.75);
    assert!(tiny.width <= 2 && tiny.height <= 2);
}

#[test]
fn atlas_caches() {
    let (mut system, b) = system();
    let mut atlas = Atlas::new(256);
    let a = glyph_for(system.fonts(), b.inter_regular, 'A');
    let first = system
        .glyph(&mut atlas, b.inter_regular, a, 16.0, 0)
        .unwrap();
    assert!(!first.tile.is_empty());
    assert_eq!(first.tile.kind, AtlasKind::Alpha);
    assert!(!first.color);
    assert_eq!(atlas.tile_count(), 1);
    let revision = atlas.pages()[first.tile.page as usize].revision;
    // The second time: the same tile, nothing rasterized or copied.
    let second = system
        .glyph(&mut atlas, b.inter_regular, a, 16.0, 0)
        .unwrap();
    assert_eq!((second.tile.x, second.tile.y), (first.tile.x, first.tile.y));
    assert_eq!((second.left, second.top), (first.left, first.top));
    assert_eq!(atlas.tile_count(), 1);
    assert_eq!(atlas.pages()[first.tile.page as usize].revision, revision);
    // A size within the quantization step is the same tile; another variant or size is not.
    assert_eq!(
        system
            .glyph(&mut atlas, b.inter_regular, a, 16.01, 0)
            .unwrap()
            .tile
            .x,
        first.tile.x
    );
    assert_eq!(atlas.tile_count(), 1);
    assert!(
        system
            .glyph(&mut atlas, b.inter_regular, a, 16.0, 1)
            .is_some()
    );
    assert!(
        system
            .glyph(&mut atlas, b.inter_regular, a, 17.0, 0)
            .is_some()
    );
    let bold_a = glyph_for(system.fonts(), b.inter_bold, 'A');
    assert!(
        system
            .glyph(&mut atlas, b.inter_bold, bold_a, 16.0, 0)
            .is_some()
    );
    assert_eq!(atlas.tile_count(), 4);
    // Out-of-range variants are clamped: 7 is 3.
    let clamped = system
        .glyph(&mut atlas, b.inter_regular, a, 16.0, 7)
        .unwrap();
    let three = system
        .glyph(&mut atlas, b.inter_regular, a, 16.0, 3)
        .unwrap();
    assert_eq!(
        (clamped.tile.x, clamped.tile.y),
        (three.tile.x, three.tile.y)
    );
    // Spaces: an empty tile, remembered.
    let space = glyph_for(system.fonts(), b.inter_regular, ' ');
    let empty = system
        .glyph(&mut atlas, b.inter_regular, space, 16.0, 0)
        .unwrap();
    assert!(empty.tile.is_empty());
    let tiles = atlas.tile_count();
    assert!(
        system
            .glyph(&mut atlas, b.inter_regular, space, 16.0, 0)
            .unwrap()
            .tile
            .is_empty()
    );
    assert_eq!(atlas.tile_count(), tiles);
    // A second text system on the same atlas knows where the tiles go.
    let mut other = TextSystem::new(BundledFonts::new().fonts);
    let shared = other
        .glyph(&mut atlas, b.inter_regular, a, 16.0, 0)
        .unwrap();
    assert_eq!((shared.left, shared.top), (first.left, first.top));
    assert_eq!(atlas.tile_count(), tiles);
}

#[test]
fn atlas_tiles() {
    let (mut system, b) = system();
    let mut atlas = Atlas::new(256);
    for c in "Zażółć gęślą jaźń ĄĆĘŁŃÓŚŹŻ".chars() {
        let g = glyph_for(system.fonts(), b.inter_regular, c);
        for variant in 0..4 {
            let image = system
                .glyph(&mut atlas, b.inter_regular, g, 20.0, variant)
                .unwrap();
            let bitmap = rasterize_glyph(
                system.fonts(),
                b.inter_regular,
                g,
                20.0,
                variant as f32 / 4.0,
            );
            assert_eq!(
                (image.tile.width, image.tile.height),
                (bitmap.width, bitmap.height)
            );
            assert_eq!((image.left, image.top), (bitmap.left, bitmap.top));
            if bitmap.width == 0 {
                continue;
            }
            // The atlas holds the bitmap.
            let page = &atlas.pages()[image.tile.page as usize];
            for y in 0..bitmap.height {
                for x in 0..bitmap.width {
                    assert_eq!(
                        page.alpha(image.tile.x + x, image.tile.y + y),
                        bitmap.coverage[(y * bitmap.width + x) as usize]
                    );
                }
            }
        }
    }
}

#[test]
fn glyph_image_invalid() {
    let (mut system, b) = system();
    let mut atlas = Atlas::default();
    assert!(system.glyph(&mut atlas, NO_FACE, 1, 16.0, 0).is_none());
    assert!(system.glyph(&mut atlas, 9999, 1, 16.0, 0).is_none());
    let zero = system
        .glyph(&mut atlas, b.inter_regular, 5, 0.0, 0)
        .unwrap();
    assert!(zero.tile.is_empty());
    let nan = system
        .glyph(&mut atlas, b.inter_regular, 5, f32::NAN, 0)
        .unwrap();
    assert!(nan.tile.is_empty());
    let missing = system
        .glyph(&mut atlas, b.inter_regular, 999_999, 16.0, 0)
        .unwrap();
    assert!(missing.tile.is_empty());
    // A huge size is clamped, not refused.
    let dot = glyph_for(system.fonts(), b.inter_regular, '.');
    let huge = system
        .glyph(&mut atlas, b.inter_regular, dot, 1e6, 0)
        .unwrap();
    assert!(!huge.tile.is_empty());
    // No fonts at all.
    let mut none = TextSystem::new(FontCollection::new());
    assert_eq!(none.fonts().face_count(), 0);
    assert!(none.glyph(&mut atlas, 0, 1, 16.0, 0).is_none());
}

#[test]
fn layout_cache_hits() {
    let (mut system, b) = system();
    let text = "Zażółć gęślą jaźń";
    let runs = [run(text.len(), b.inter_regular, 16.0, 0)];
    let a = system.layout(text, &runs, &wrap(100.0));
    let c = system.layout(text, &runs, &wrap(100.0));
    assert!(Arc::ptr_eq(&a, &c));
    assert_eq!(system.cached_layouts(), 1);
    assert_eq!(a.text(), text);
    assert_eq!(a.lines().len(), 2);
    // The same as laying it out directly.
    let direct = layout_paragraph(system.fonts(), text, &runs, &wrap(100.0));
    assert_eq!(a.lines().len(), direct.lines().len());
    assert_eq!(a.size(), direct.size());
    // Used in the next frame too: still the same object.
    system.end_frame();
    assert!(Arc::ptr_eq(&system.layout(text, &runs, &wrap(100.0)), &a));
    assert_eq!(system.cached_layouts(), 1);
}

/// A font added between frames (the browser's fonts fetched after the first): the layouts cached
/// before it are not handed out again — the next one draws the character with the new face.
#[test]
fn layout_after_fonts_added() {
    let mut fonts = FontCollection::new();
    let inter = load_face(&mut fonts, "ui/BrulionInter-Regular.ttf");
    fonts.set_fallback_families(&["Brulion Emoji"]);
    let mut system = TextSystem::new(fonts);
    let text = "Gęś 😀";
    let runs = [run(text.len(), inter, 16.0, 0)];
    let none = ParagraphStyle::default();
    let before = system.layout(text, &runs, &none);
    assert_eq!(before.glyphs().last().unwrap().face, inter); // Inter's .notdef
    assert_eq!(before.glyphs().last().unwrap().glyph, 0);
    assert!(Arc::ptr_eq(&system.layout(text, &runs, &none), &before));
    let emoji = system
        .fonts_mut()
        .add_fonts(&[FontSource::Bytes(read_font("BrulionEmoji.ttf"))]);
    assert_eq!(emoji.len(), 1);
    let after = system.layout(text, &runs, &none);
    assert!(!Arc::ptr_eq(&after, &before));
    assert_eq!(after.glyphs().last().unwrap().face, emoji[0]);
    assert_ne!(after.glyphs().last().unwrap().glyph, 0);
    assert_eq!(after.glyphs()[0].face, inter);
    // Cached again; the same font added again lays nothing out anew.
    system
        .fonts_mut()
        .add_fonts(&[FontSource::Bytes(read_font("BrulionEmoji.ttf"))]);
    assert!(Arc::ptr_eq(&system.layout(text, &runs, &none), &after));
    // Neither a layout of the previous frame nor its shaping for another width survives a change.
    system.end_frame();
    system.fonts_mut().set_fallback_families(&["Brulion Inter"]);
    assert!(!Arc::ptr_eq(&system.layout(text, &runs, &none), &after));
    let mut narrow = FontCollection::new();
    let narrow_inter = load_face(&mut narrow, "ui/BrulionInter-Regular.ttf");
    let mut rewrapped = TextSystem::new(narrow);
    let narrow_runs = [run(text.len(), narrow_inter, 16.0, 0)];
    assert_eq!(
        rewrapped
            .layout(text, &narrow_runs, &none)
            .glyphs()
            .last()
            .unwrap()
            .glyph,
        0
    );
    let late = load_face(rewrapped.fonts_mut(), "BrulionEmoji.ttf");
    assert_eq!(
        rewrapped
            .layout(text, &narrow_runs, &wrap(500.0))
            .glyphs()
            .last()
            .unwrap()
            .face,
        late
    );
}

#[test]
fn layout_cache_generations() {
    let (mut system, b) = system();
    let (one, two) = ("jeden", "dwa");
    let r1 = [run(one.len(), b.inter_regular, 16.0, 0)];
    let r2 = [run(two.len(), b.inter_regular, 16.0, 0)];
    let none = ParagraphStyle::default();
    // Frame 1 uses both.
    let a = system.layout(one, &r1, &none);
    let c = system.layout(two, &r2, &none);
    assert_eq!(system.cached_layouts(), 2);
    system.end_frame();
    assert_eq!(system.cached_layouts(), 2);
    // Frame 2 uses only the first: the second survives this frame's end only as unused, then goes.
    assert!(Arc::ptr_eq(&system.layout(one, &r1, &none), &a));
    assert_eq!(system.cached_layouts(), 2);
    system.end_frame();
    assert_eq!(system.cached_layouts(), 1);
    assert!(!Arc::ptr_eq(&system.layout(two, &r2, &none), &c)); // laid out again
    system.end_frame();
    system.end_frame();
    assert_eq!(system.cached_layouts(), 0);
    // Layouts handed out stay valid after eviction.
    assert_eq!(a.text(), one);
    assert_eq!(c.text(), two);
}

#[test]
fn layout_cache_rewraps() {
    let (mut system, b) = system();
    let text = "Zażółć gęślą jaźń, źdźbło chrząszcza w trzcinie";
    // The C++ runs: 10 UTF-16 units of Inter, then the rest of Literata Italic.
    let first = support::b(text, 10);
    let runs = [
        run(first, b.inter_regular, 16.0, 1),
        run(text.len(), b.literata_italic, 18.0, 2),
    ];
    let wide = system.layout(text, &runs, &wrap(400.0));
    // Another width: rewrapped from the cached shaping, equal to a fresh layout.
    for width in [50.0f32, 120.0, 400.0, 10.0] {
        let l = system.layout(text, &runs, &wrap(width));
        let direct = layout_paragraph(system.fonts(), text, &runs, &wrap(width));
        assert_eq!(l.lines().len(), direct.lines().len());
        assert_eq!(l.size(), direct.size());
        assert_eq!(l.glyphs().len(), direct.glyphs().len());
        for (x, y) in l.glyphs().iter().zip(direct.glyphs()) {
            assert_eq!(x.glyph, y.glyph);
            assert!((x.position.x - y.position.x).abs() < 1e-3);
            assert!((x.position.y - y.position.y).abs() < 1e-3);
        }
    }
    assert!(Arc::ptr_eq(
        &system.layout(text, &runs, &wrap(400.0)),
        &wide
    ));
    assert_eq!(system.cached_layouts(), 4);
}

#[test]
fn layout_cache_keys() {
    let (mut system, b) = system();
    let text = "Łódź";
    let r = run(text.len(), b.inter_regular, 16.0, 0);
    let none = ParagraphStyle::default();
    let base = system.layout(text, std::slice::from_ref(&r), &none);
    let mut differs = |other: &FontRun, style: &ParagraphStyle| {
        !Arc::ptr_eq(
            &system.layout(text, std::slice::from_ref(other), style),
            &base,
        )
    };
    assert!(differs(
        &FontRun {
            style_index: 3,
            ..r.clone()
        },
        &none
    ));
    assert!(differs(
        &FontRun {
            font_size: 17.0,
            ..r.clone()
        },
        &none
    ));
    assert!(differs(
        &FontRun {
            face: b.inter_bold,
            ..r.clone()
        },
        &none
    ));
    assert!(differs(
        &FontRun {
            features: "-kern".into(),
            ..r.clone()
        },
        &none
    ));
    assert!(differs(
        &FontRun {
            language: "pl".into(),
            ..r.clone()
        },
        &none
    ));
    assert!(differs(&r, &wrap(50.0)));
    assert!(differs(
        &r,
        &ParagraphStyle {
            line_height: 30.0,
            ..Default::default()
        }
    ));
    assert!(!differs(&r, &none));
    assert_eq!(
        system
            .layout("Lodz", std::slice::from_ref(&r), &none)
            .text(),
        "Lodz"
    );
    // Several runs of different shape with the same total.
    let two = [
        run(3, b.inter_regular, 16.0, 0),
        run(text.len() - 3, b.inter_regular, 16.0, 0),
    ];
    assert!(!Arc::ptr_eq(&system.layout(text, &two, &none), &base));
    // Empty text and no runs.
    assert_eq!(system.layout("", &[], &none).lines().len(), 1);
}
