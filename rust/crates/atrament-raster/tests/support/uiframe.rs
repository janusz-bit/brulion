//! The synthetic UI frame of `tests/atrament/raster/tst_atrament_raster.cpp`'s uiFrameTime, built
//! the same way (the same generator, the same order): a busy desktop window of 1280 × 800 — a
//! sidebar and panes, cards and a popup with shadows, 2 000 small rounded quads with borders,
//! 5 000 glyphs from a filled atlas. Shared by `tests/uiframe.rs` and `examples/uiframe.rs`.

use atrament_base::*;
use atrament_scene::*;

pub const WIDTH: i32 = 1280;
pub const HEIGHT: i32 = 800;
/// FNV-1a of the C++ renderer's pixels of this frame (printed by oracle/run.sh).
#[allow(dead_code)] // (the example does not compare)
pub const CPP_PIXELS_FNV: u64 = 0x7c48899661ddc06d;

fn quad(bounds: Rect, fill: Color, radii: Corners, widths: Edges, border: Color) -> Quad {
    Quad {
        bounds,
        background: Background::solid(fill),
        corner_radii: radii,
        border_widths: widths,
        border_color: border,
        ..Default::default()
    }
}

fn color(next: &mut impl FnMut(i32) -> i32, alpha: f32) -> Color {
    Color::new(
        next(256) as f32 / 255.0,
        next(256) as f32 / 255.0,
        next(256) as f32 / 255.0,
        alpha,
    )
}

pub fn ui_frame() -> (Scene, Atlas) {
    let mut seed: u32 = 0x9e3779b9;
    let mut next = |n: i32| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        ((seed >> 8) % n as u32) as i32
    };
    let mut atlas = Atlas::new(1024);
    let mut glyphs = Vec::new();
    for g in 0..160u64 {
        let w = 5 + next(5);
        let h = 8 + next(6);
        let tile = atlas
            .get_or_insert(1000 + g, AtlasKind::Alpha, || {
                let mut r = CoverageRasterizer::new();
                r.reset(w, h);
                let inset = 0.3 + next(10) as f32 / 20.0;
                let (wf, hf) = (w as f32, h as f32);
                r.move_to(pt(inset, inset));
                r.line_to(pt(wf - inset, inset * 2.0));
                r.line_to(pt(wf - inset, hf - inset));
                r.line_to(pt(inset * 3.0, hf - inset));
                r.close();
                r.move_to(pt(wf / 2.0 - 1.2, hf / 3.0));
                r.line_to(pt(wf / 2.0 - 1.2, hf * 2.0 / 3.0));
                r.line_to(pt(wf / 2.0 + 1.2, hf * 2.0 / 3.0));
                r.line_to(pt(wf / 2.0 + 1.2, hf / 3.0));
                r.close();
                let mut pixels = vec![0u8; (w * h) as usize];
                r.accumulate_bytes(&mut pixels, w as usize);
                Some(AtlasBitmap {
                    width: w,
                    height: h,
                    bytes_per_pixel: 1,
                    pixels,
                })
            })
            .expect("a glyph");
        glyphs.push(tile);
    }
    let window = ContentMask::new(Rect::from_xywh(0.0, 0.0, WIDTH as f32, HEIGHT as f32));
    let mut scene = Scene::new();
    let add = |scene: &mut Scene, mut q: Quad| {
        q.mask = window;
        scene.insert(q);
    };
    let none = Edges::default();
    let square = Corners::default();
    add(
        &mut scene,
        quad(
            Rect::from_xywh(0.0, 0.0, WIDTH as f32, HEIGHT as f32),
            rgb(0xf7f5f0),
            square,
            none,
            Color::default(),
        ),
    );
    add(
        &mut scene,
        quad(
            Rect::from_xywh(0.0, 0.0, 260.0, HEIGHT as f32),
            rgb(0xebe7df),
            square,
            Edges::new(0.0, 1.0, 0.0, 0.0),
            rgb(0xd8d2c6),
        ),
    );
    add(
        &mut scene,
        quad(
            Rect::from_xywh(260.0, 0.0, (WIDTH - 260) as f32, 44.0),
            rgb(0xfbfaf7),
            square,
            Edges::new(0.0, 0.0, 1.0, 0.0),
            rgb(0xd8d2c6),
        ),
    );
    for i in 0..4 {
        let card = Rect::from_xywh(290.0 + i as f32 * 240.0, 70.0, 220.0, 140.0);
        scene.insert(Shadow {
            bounds: card.translated(pt(0.0, 2.0)),
            mask: window,
            color: Color::new(0.0, 0.0, 0.0, 0.12),
            blur_radius: 12.0,
            corner_radii: Corners::all(10.0),
        });
        add(
            &mut scene,
            quad(
                card,
                WHITE,
                Corners::all(10.0),
                Edges::all(1.0),
                rgb(0xe2ddd3),
            ),
        );
    }
    for _ in 0..2000 {
        let w = (12 + next(70)) as f32;
        let h = (12 + next(18)) as f32;
        let x = next(WIDTH - w as i32) as f32;
        let y = next(HEIGHT - h as i32) as f32;
        let translucent = next(10) < 3;
        let fill = color(&mut next, if translucent { 0.25 } else { 1.0 });
        let radii = Corners::all(next((h / 2.0) as i32 + 1) as f32);
        let widths = if next(2) != 0 {
            Edges::all(1.0)
        } else {
            Edges::default()
        };
        let border = color(&mut next, 1.0);
        let mut q = quad(Rect::from_xywh(x, y, w, h), fill, radii, widths, border);
        if next(20) == 0 {
            let angle = next(360) as f32;
            let from = color(&mut next, 1.0);
            let to = color(&mut next, 1.0);
            q.background = Background::linear(angle, from, to);
        }
        add(&mut scene, q);
    }
    let mut sprites = 0;
    let mut line = 0;
    while sprites < 5000 {
        let y = (56 + (line % 40) * 18) as f32;
        let mut x = 280.0 + ((line / 40) * 7) as f32;
        while x < (WIDTH - 20) as f32 && sprites < 5000 {
            let tile = glyphs[next(glyphs.len() as i32) as usize];
            let dy = next(3) as f32;
            let color = if next(10) == 0 {
                Color::new(0.2, 0.3, 0.8, 0.8)
            } else {
                rgb(0x2b2a28)
            };
            scene.insert(MonochromeSprite {
                bounds: Rect::from_xywh(x, y + dy, tile.width as f32, tile.height as f32),
                mask: window,
                color,
                tile,
            });
            sprites += 1;
            x += (tile.width + 1 + if next(7) == 0 { 5 } else { 0 }) as f32;
        }
        line += 1;
    }
    let popup = Rect::from_xywh(700.0, 300.0, 420.0, 280.0);
    scene.insert(Shadow {
        bounds: popup.translated(pt(0.0, 8.0)),
        mask: window,
        color: Color::new(0.0, 0.0, 0.0, 0.25),
        blur_radius: 32.0,
        corner_radii: Corners::all(12.0),
    });
    add(
        &mut scene,
        quad(
            popup,
            WHITE,
            Corners::all(12.0),
            Edges::all(1.0),
            rgb(0xd8d2c6),
        ),
    );
    (scene, atlas)
}
