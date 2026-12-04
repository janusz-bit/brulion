//! The scenes' pieces shared by the frame tests (tests/atrament/gpucases.h's helpers).
#![allow(dead_code)]

use atrament_base::{Color, Corners, CoverageRasterizer, Edges, Pixel, Rect, pt};
use atrament_scene::{
    AtlasBitmap, AtlasTile, Background, ContentMask, MonochromeSprite, Quad, Shadow,
};

pub fn everywhere() -> ContentMask {
    ContentMask::new(Rect::from_xywh(-1e6, -1e6, 2e6, 2e6))
}

pub fn quad(bounds: Rect, fill: Color) -> Quad {
    quad_with(
        bounds,
        fill,
        Corners::default(),
        Edges::default(),
        Color::default(),
    )
}

pub fn quad_with(bounds: Rect, fill: Color, radii: Corners, widths: Edges, border: Color) -> Quad {
    Quad {
        bounds,
        mask: everywhere(),
        background: Background::solid(fill),
        corner_radii: radii,
        border_widths: widths,
        border_color: border,
    }
}

pub fn shadow(bounds: Rect, color: Color, blur: f32) -> Shadow {
    Shadow {
        bounds,
        mask: everywhere(),
        color,
        blur_radius: blur,
        corner_radii: Corners::default(),
    }
}

/// A glyph-like A8 bitmap: an anti-aliased quadrilateral with a bar cut out.
pub fn glyph_bitmap(w: i32, h: i32, inset: f32) -> AtlasBitmap {
    let mut r = CoverageRasterizer::new();
    r.reset(w, h);
    let (fw, fh) = (w as f32, h as f32);
    r.move_to(pt(inset, inset));
    r.line_to(pt(fw - inset, inset * 2.0));
    r.line_to(pt(fw - inset, fh - inset));
    r.line_to(pt(inset * 3.0, fh - inset));
    r.close();
    r.move_to(pt(fw / 2.0 - 1.2, fh / 3.0));
    r.line_to(pt(fw / 2.0 - 1.2, fh * 2.0 / 3.0));
    r.line_to(pt(fw / 2.0 + 1.2, fh * 2.0 / 3.0));
    r.line_to(pt(fw / 2.0 + 1.2, fh / 3.0));
    r.close();
    let mut pixels = vec![0u8; (w * h) as usize];
    r.accumulate_bytes(&mut pixels, w as usize);
    AtlasBitmap {
        width: w,
        height: h,
        bytes_per_pixel: 1,
        pixels,
    }
}

/// A sprite of `tile` at x, y in its own size.
pub fn glyph_at(tile: AtlasTile, x: f32, y: f32, color: Color) -> MonochromeSprite {
    MonochromeSprite {
        bounds: Rect::from_xywh(x, y, tile.width as f32, tile.height as f32),
        mask: everywhere(),
        color,
        tile,
    }
}

/// A premultiplied test pattern: hues across, alpha falling down.
pub fn pattern(w: i32, h: i32) -> Vec<Pixel> {
    let mut pixels = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let a = 255 - y * 160 / (h - 1).max(1);
            let r = (x * 255 / (w - 1).max(1)) * a / 255;
            let g = (if (x + y) % 3 == 0 { 255 } else { 40 }) * a / 255;
            let b = (255 - x * 255 / (w - 1).max(1)) * a / 255;
            pixels.push(Pixel::new(r as u8, g as u8, b as u8, a as u8));
        }
    }
    pixels
}
