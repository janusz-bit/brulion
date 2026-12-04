//! `tests/atrament/raster/tst_atrament_raster.cpp`, ported: exact values where the maths is exact
//! (solid interiors, pixels outside, half-covered edges within ±2), properties elsewhere
//! (symmetry, falloff, endpoints, clipping), malformed input. (Its uiFrameTime is
//! `tests/uiframe.rs` and `examples/uiframe.rs`.)

use std::f64::consts::PI;
use std::sync::Arc;

use atrament_base::*;
use atrament_raster::*;
use atrament_scene::*;

const HUGE: f32 = 1e30;
const INF: f32 = f32::INFINITY;
const NAN: f32 = f32::NAN;

fn everywhere() -> ContentMask {
    ContentMask::new(Rect::from_xywh(-1e6, -1e6, 2e6, 2e6))
}

fn px(r: u8, g: u8, b: u8, a: u8) -> Pixel {
    Pixel::new(r, g, b, a)
}

const NONE: Pixel = Pixel::new(0, 0, 0, 0);

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_xywh(x, y, w, h)
}

/// The pixel a premultiplied colour gives on its own.
fn opaque_pixel(c: Color) -> Pixel {
    blend_over(NONE, PremulColor::from_color(c), 1.0)
}

fn near(a: Pixel, b: Pixel, tolerance: i32) -> bool {
    (a.r as i32 - b.r as i32).abs() <= tolerance
        && (a.g as i32 - b.g as i32).abs() <= tolerance
        && (a.b as i32 - b.b as i32).abs() <= tolerance
        && (a.a as i32 - b.a as i32).abs() <= tolerance
}

fn quad(bounds: Rect, fill: Color) -> Quad {
    quad_with(
        bounds,
        fill,
        Corners::default(),
        Edges::default(),
        Color::default(),
    )
}

fn rounded(bounds: Rect, fill: Color, radii: Corners) -> Quad {
    quad_with(bounds, fill, radii, Edges::default(), Color::default())
}

fn quad_with(bounds: Rect, fill: Color, radii: Corners, widths: Edges, border: Color) -> Quad {
    Quad {
        bounds,
        mask: everywhere(),
        background: Background::solid(fill),
        corner_radii: radii,
        border_widths: widths,
        border_color: border,
    }
}

fn shadow(bounds: Rect, color: Color, blur: f32, radii: Corners) -> Shadow {
    Shadow {
        bounds,
        mask: everywhere(),
        color,
        blur_radius: blur,
        corner_radii: radii,
    }
}

fn alpha_sum(t: &RasterTarget) -> f64 {
    t.pixels.iter().map(|p| p.a as f64 / 255.0).sum()
}

fn alpha_bitmap(w: i32, h: i32, values: Vec<u8>) -> AtlasBitmap {
    AtlasBitmap {
        width: w,
        height: h,
        bytes_per_pixel: 1,
        pixels: values,
    }
}

fn color_bitmap(w: i32, h: i32, values: &[Pixel]) -> AtlasBitmap {
    AtlasBitmap {
        width: w,
        height: h,
        bytes_per_pixel: 4,
        pixels: values.iter().flat_map(|p| [p.r, p.g, p.b, p.a]).collect(),
    }
}

/// A bilinear sample of a 2×2 texture at texel-space (u, v), as the renderer defines it (texel
/// centres at i + 0.5, clamped to the edge), in doubles.
fn bilinear_reference(tex: &[Pixel; 4], u: f64, v: f64) -> Pixel {
    let u = (u - 0.5).clamp(0.0, 1.0);
    let v = (v - 0.5).clamp(0.0, 1.0);
    let ch = |get: fn(&Pixel) -> u8| {
        let top = get(&tex[0]) as f64 * (1.0 - u) + get(&tex[1]) as f64 * u;
        let bottom = get(&tex[2]) as f64 * (1.0 - u) + get(&tex[3]) as f64 * u;
        (top * (1.0 - v) + bottom * v).round() as u8
    };
    px(ch(|p| p.r), ch(|p| p.g), ch(|p| p.b), ch(|p| p.a))
}

fn render_full(
    scene: &Scene,
    w: i32,
    h: i32,
    clear: Color,
    atlas: Option<&Atlas>,
    damage: Option<Rect>,
) -> (RasterTarget, RasterStats) {
    let empty = Atlas::default();
    let mut target = RasterTarget::new(w, h);
    let stats = RasterRenderer::new().render_target(
        scene,
        atlas.unwrap_or(&empty),
        &mut target,
        clear,
        damage,
    );
    (target, stats)
}

fn render(scene: &Scene, w: i32, h: i32, clear: Color) -> RasterTarget {
    render_full(scene, w, h, clear, None, None).0
}

fn render_atlas(scene: &Scene, w: i32, h: i32, clear: Color, atlas: &Atlas) -> RasterTarget {
    render_full(scene, w, h, clear, Some(atlas), None).0
}

fn scene_of(primitives: impl IntoIterator<Item = Primitive>) -> Scene {
    let mut s = Scene::new();
    for p in primitives {
        s.insert(p);
    }
    s
}

#[test]
fn clears_to_clear_color() {
    let scene = Scene::new();
    let (opaque, stats) = render_full(&scene, 7, 5, rgb(0x336699), None, None);
    assert_eq!(stats.primitives, 0);
    assert_eq!(stats.pixels_touched, 0);
    assert!(
        opaque
            .pixels
            .iter()
            .all(|p| *p == px(0x33, 0x66, 0x99, 255))
    );
    // A translucent clear colour is stored premultiplied.
    let translucent = render(&scene, 3, 3, Color::new(1., 0.5, 0., 0.5));
    assert!(translucent.pixels.iter().all(|p| *p == px(128, 64, 0, 128)));
    // An empty target is not an error.
    assert!(render(&scene, 0, 0, TRANSPARENT).pixels.is_empty());
}

#[test]
fn blend_over_arithmetic() {
    let rows = [
        (
            "opaque replaces",
            px(0, 0, 255, 255),
            rgb(0xff0000),
            1.0,
            px(255, 0, 0, 255),
        ),
        // 8-bit arithmetic: the source rounds to 128 first, the rest 255 × 127 / 255.
        (
            "half red over blue",
            px(0, 0, 255, 255),
            Color::new(1., 0., 0., 0.5),
            1.0,
            px(128, 0, 127, 255),
        ),
        (
            "quarter green over half blue",
            px(0, 0, 128, 128),
            Color::new(0., 1., 0., 0.25),
            1.0,
            px(0, 64, 96, 160),
        ),
        (
            "half coverage of white",
            px(0, 0, 0, 0),
            WHITE,
            0.5,
            px(128, 128, 128, 128),
        ),
        (
            "no coverage",
            px(10, 20, 30, 40),
            WHITE,
            0.0,
            px(10, 20, 30, 40),
        ),
        (
            "coverage above 1",
            px(10, 20, 30, 40),
            BLACK,
            3.0,
            px(0, 0, 0, 255),
        ),
        (
            "NaN coverage",
            px(10, 20, 30, 40),
            BLACK,
            NAN,
            px(10, 20, 30, 40),
        ),
        (
            "transparent",
            px(10, 20, 30, 40),
            TRANSPARENT,
            1.0,
            px(10, 20, 30, 40),
        ),
    ];
    for (name, dst, src, cov, expected) in rows {
        assert_eq!(
            blend_over(dst, PremulColor::from_color(src), cov),
            expected,
            "{name}"
        );
    }
    // Out-of-range premultiplied input is clamped (colour ≤ alpha ≤ 1), never wraps.
    let wild = PremulColor {
        r: 2.,
        g: -1.,
        b: NAN,
        a: 1.,
    };
    assert_eq!(blend_over(NONE, wild, 1.), px(255, 0, 0, 255));
}

#[test]
fn quad_interior_exact() {
    let rows = [
        ("opaque on transparent", rgb(0x2a9d8f), TRANSPARENT),
        (
            "translucent on opaque",
            Color::new(0.9, 0.2, 0.1, 0.35),
            rgb(0x264653),
        ),
        (
            "translucent on translucent",
            Color::new(0.1, 0.2, 0.9, 0.6),
            Color::new(1., 1., 1., 0.5),
        ),
    ];
    for (name, fill, clear) in rows {
        let scene = scene_of([rounded(r(10., 10., 30., 20.), fill, Corners::all(4.)).into()]);
        let (t, stats) = render_full(&scene, 60, 40, clear, None, None);
        let background = opaque_pixel(clear);
        let inside = blend_over(background, PremulColor::from_color(fill), 1.);
        assert_eq!(stats.primitives, 1, "{name}");
        for y in 0..t.height {
            for x in 0..t.width {
                let inn = (10..40).contains(&x) && (10..30).contains(&y);
                let corner = !(14..36).contains(&x) && !(14..26).contains(&y);
                if !inn {
                    assert_eq!(t.at(x, y), background, "{name} {x},{y}");
                } else if !corner {
                    assert_eq!(t.at(x, y), inside, "{name} {x},{y}");
                }
            }
        }
    }
}

#[test]
fn quad_half_pixel_edges() {
    let scene = scene_of([quad(Rect::from_ltrb(10.5, 4., 30.5, 12.5), WHITE).into()]);
    let t = render(&scene, 40, 16, TRANSPARENT);
    let half = px(128, 128, 128, 128);
    for y in 4..12 {
        assert!(near(t.at(10, y), half, 2), "{y}");
        assert!(near(t.at(30, y), half, 2));
        assert_eq!(t.at(11, y), px(255, 255, 255, 255));
        assert_eq!(t.at(9, y), NONE);
        assert_eq!(t.at(31, y), NONE);
    }
    for x in 11..30 {
        assert!(near(t.at(x, 12), half, 2));
        assert_eq!(t.at(x, 13), NONE);
        assert_eq!(t.at(x, 3), NONE);
    }
    // The corner pixel is covered no more than the edges next to it.
    assert!(t.at(10, 12).a <= t.at(10, 11).a);
}

#[test]
fn rounded_quad_symmetry_and_area() {
    let radius = 8.;
    let scene = scene_of([rounded(r(10., 10., 40., 30.), BLACK, Corners::all(radius)).into()]);
    let t = render(&scene, 60, 50, TRANSPARENT);
    // Mirror images across both centre lines (x = 30, y = 25) are identical.
    for y in 0..50 {
        for x in 0..60 {
            assert_eq!(t.at(x, y), t.at(59 - x, y));
            assert_eq!(t.at(x, y), t.at(x, 49 - y));
        }
    }
    // The corner pixel lies outside the arc; the straight edge past it is solid.
    assert_eq!(t.at(10, 10), NONE);
    assert_eq!(t.at(18, 10), px(0, 0, 0, 255));
    assert_eq!(t.at(10, 18), px(0, 0, 0, 255));
    // Coverage adds up to the area: w·h − (4 − π)·r².
    let area = 40.0 * 30.0 - (4.0 - PI) * (radius * radius) as f64;
    assert!(
        (alpha_sum(&t) - area).abs() < 1.0,
        "{} vs {area}",
        alpha_sum(&t)
    );
}

#[test]
fn corner_radii_clamped() {
    let rows = [
        ("huge", HUGE, 15.),
        ("infinite", INF, 15.),
        ("just above half", 15.5, 15.),
        ("NaN", NAN, 0.),
        ("negative", -5., 0.),
    ];
    for (name, radius, equivalent) in rows {
        let bounds = r(5., 5., 50., 30.);
        let make = |radius: f32| {
            scene_of([quad_with(
                bounds,
                rgb(0x6a4c93),
                Corners::all(radius),
                Edges::all(3.),
                rgb(0xffca3a),
            )
            .into()])
        };
        let ta = render(&make(radius), 60, 40, TRANSPARENT);
        let tb = render(&make(equivalent), 60, 40, TRANSPARENT);
        assert!(ta.pixels == tb.pixels, "{name}");
        // A pill: the middle of the left edge is solid.
        if equivalent == 15. {
            assert!(near(ta.at(5, 20), opaque_pixel(rgb(0xffca3a)), 3), "{name}");
        }
    }
}

#[test]
fn per_corner_radii() {
    let scene =
        scene_of([rounded(r(0., 0., 40., 40.), WHITE, Corners::new(0., 10., 0., 10.)).into()]);
    let t = render(&scene, 40, 40, TRANSPARENT);
    let full = px(255, 255, 255, 255);
    assert_eq!(t.at(0, 0), full); // square
    assert_eq!(t.at(39, 0), NONE); // rounded
    assert_eq!(t.at(39, 39), full);
    assert_eq!(t.at(0, 39), NONE);
    assert_eq!(t.at(20, 0), full);
    assert_eq!(t.at(0, 20), full);
}

#[test]
fn borders_per_side() {
    let border = rgb(0xff0000);
    let fill = rgb(0x00ff00);
    // Widths: top 2, right 4, bottom 6, left 8.
    let scene = scene_of([quad_with(
        r(10., 10., 40., 30.),
        fill,
        Corners::default(),
        Edges::new(2., 4., 6., 8.),
        border,
    )
    .into()]);
    let t = render(&scene, 60, 50, TRANSPARENT);
    let b = opaque_pixel(border);
    let f = opaque_pixel(fill);
    for x in 10..50 {
        for y in [10, 11, 39, 34] {
            assert_eq!(t.at(x, y), b, "{x},{y}");
        }
    }
    for y in 12..34 {
        for x in 10..18 {
            assert_eq!(t.at(x, y), b);
        }
        for x in 18..46 {
            assert_eq!(t.at(x, y), f);
        }
        for x in 46..50 {
            assert_eq!(t.at(x, y), b);
        }
    }
    assert_eq!(t.at(30, 12), f);
    assert_eq!(t.at(30, 33), f);
    assert_eq!(t.at(30, 40), NONE);
    // Half-pixel widths: the inner edge pixel mixes fill and border half and half.
    let half = scene_of([quad_with(
        r(0., 0., 20., 20.),
        rgb(0x0000ff),
        Corners::default(),
        Edges::all(1.5),
        rgb(0xff0000),
    )
    .into()]);
    let th = render(&half, 20, 20, TRANSPARENT);
    assert_eq!(th.at(0, 10), px(255, 0, 0, 255));
    assert!(near(th.at(1, 10), px(128, 0, 128, 255), 2));
    assert_eq!(th.at(2, 10), px(0, 0, 255, 255));
}

#[test]
fn translucent_border_over_fill() {
    // The fill lies under the border (background-clip: border-box): a translucent border shows it.
    let fill = rgb(0x0000ff);
    let border = Color::new(1., 0., 0., 0.5);
    let scene = scene_of([quad_with(
        r(0., 0., 20., 20.),
        fill,
        Corners::default(),
        Edges::all(3.),
        border,
    )
    .into()]);
    let t = render(&scene, 20, 20, rgb(0x00ff00));
    let under_border = blend_over(opaque_pixel(fill), PremulColor::from_color(border), 1.);
    assert!(near(t.at(1, 10), under_border, 1));
    assert_eq!(t.at(10, 10), opaque_pixel(fill));
    // A translucent fill with a translucent border: both blend over what was there.
    let thin = Color::new(0., 0., 1., 0.5);
    let both = scene_of([quad_with(
        r(0., 0., 20., 20.),
        thin,
        Corners::default(),
        Edges::all(3.),
        border,
    )
    .into()]);
    let tb = render(&both, 20, 20, rgb(0x00ff00));
    let green = opaque_pixel(rgb(0x00ff00));
    let expected = blend_over(
        blend_over(green, PremulColor::from_color(thin), 1.),
        PremulColor::from_color(border),
        1.,
    );
    assert!(near(tb.at(1, 10), expected, 1), "{:?}", tb.at(1, 10));
    assert_eq!(
        tb.at(10, 10),
        blend_over(green, PremulColor::from_color(thin), 1.)
    );
}

#[test]
fn border_only_keeps_inside() {
    let scene = scene_of([
        quad(r(0., 0., 30., 30.), rgb(0x123456)).into(),
        quad_with(
            r(5., 5., 20., 20.),
            TRANSPARENT,
            Corners::all(6.),
            Edges::all(1.),
            WHITE,
        )
        .into(),
    ]);
    let t = render(&scene, 30, 30, TRANSPARENT);
    let under = opaque_pixel(rgb(0x123456));
    for y in 9..21 {
        for x in 9..21 {
            assert_eq!(t.at(x, y), under);
        }
    }
    assert_eq!(t.at(15, 5), px(255, 255, 255, 255));
    assert_eq!(t.at(5, 15), px(255, 255, 255, 255));
    assert_eq!(t.at(15, 6), under);
}

#[test]
fn rounded_border_ring() {
    // Radius 10, border 2: the ring lies between the circles of radius 8 and 10 around (20, 20).
    let scene = scene_of([quad_with(
        r(10., 10., 40., 40.),
        rgb(0x0000ff),
        Corners::all(10.),
        Edges::all(2.),
        rgb(0xff0000),
    )
    .into()]);
    let t = render(&scene, 60, 60, TRANSPARENT);
    assert_eq!(t.at(13, 13), px(255, 0, 0, 255)); // centre 9.19 from the arcs' centre
    assert_eq!(t.at(15, 15), px(0, 0, 255, 255)); // 6.36: inside the inner arc
    assert_eq!(t.at(10, 10), NONE); // 13.4: outside
    assert_eq!(t.at(44, 44), px(0, 0, 255, 255));
    assert_eq!(t.at(46, 46), px(255, 0, 0, 255));
    // Every pixel of the quad is opaque but for the anti-aliased outer arc: no fringe of the fill.
    for y in 10..50 {
        for x in 10..50 {
            if t.at(x, y).a < 255 {
                assert_eq!(t.at(x, y).b, 0);
            }
        }
    }
}

#[test]
fn gradient_endpoints() {
    let rows = [
        ("to right", 90., r(0., 0., 100., 10.), (0, 5), (99, 5)),
        ("to left", 270., r(0., 0., 100., 10.), (99, 5), (0, 5)),
        ("to bottom", 180., r(0., 0., 10., 100.), (5, 0), (5, 99)),
        ("to top", 0., r(0., 0., 10., 100.), (5, 99), (5, 0)),
        ("to top right", 45., r(0., 0., 100., 100.), (0, 99), (99, 0)),
        (
            "to bottom left, wide",
            225.,
            r(0., 0., 100., 40.),
            (99, 0),
            (0, 39),
        ),
        ("full turn", -270., r(0., 0., 100., 10.), (0, 5), (99, 5)),
    ];
    for (name, angle, bounds, from, to) in rows {
        let mut q = quad(bounds, rgb(0xff0000));
        q.background = Background::linear(angle, rgb(0xff0000), rgb(0x0000ff));
        let t = render(
            &scene_of([q.into()]),
            bounds.width() as i32,
            bounds.height() as i32,
            TRANSPARENT,
        );
        assert!(
            near(t.at(from.0, from.1), px(255, 0, 0, 255), 2),
            "{name}: {:?}",
            t.at(from.0, from.1)
        );
        assert!(
            near(t.at(to.0, to.1), px(0, 0, 255, 255), 2),
            "{name}: {:?}",
            t.at(to.0, to.1)
        );
        // Along the line between the two the red falls, the blue rises, and every pixel is opaque.
        let steps = 50;
        let mut last_red = 256;
        for i in 0..=steps {
            let x = from.0 + (to.0 - from.0) * i / steps;
            let y = from.1 + (to.1 - from.1) * i / steps;
            let p = t.at(x, y);
            assert_eq!(p.a, 255, "{name}");
            assert!(p.r as i32 <= last_red, "{name}");
            last_red = p.r as i32;
            assert!((p.r as i32 + p.b as i32 - 255).abs() <= 1, "{name}");
        }
    }
}

#[test]
fn gradient_premultiplied() {
    // From transparent to white: halfway is half-transparent white, not grey.
    let mut q = quad(r(0., 0., 100., 4.), WHITE);
    q.background = Background::linear(90., TRANSPARENT, WHITE);
    let t = render(&scene_of([q.into()]), 100, 4, TRANSPARENT);
    assert!(near(t.at(50, 2), px(129, 129, 129, 129), 2));
    for x in 0..100 {
        assert_eq!(t.at(x, 1).r, t.at(x, 1).a);
    }
}

#[test]
fn shadow_falloff() {
    // σ = 10, reaching 30 beyond the bounds.
    let bounds = r(60., 60., 80., 60.);
    let scene = scene_of([shadow(bounds, BLACK, 20., Corners::all(8.)).into()]);
    let (t, stats) = render_full(&scene, 200, 180, TRANSPARENT, None, None);
    assert_eq!(stats.primitives, 1);
    // Nearly opaque in the middle, nothing beyond 3σ.
    assert!(t.at(99, 89).a >= 250);
    for y in 0..180 {
        assert_eq!(t.at(29, y), NONE);
        assert_eq!(t.at(170, y), NONE);
    }
    for x in 0..200 {
        assert_eq!(t.at(x, 29), NONE);
        assert_eq!(t.at(x, 150), NONE);
    }
    // Half the strength at the edge of the box, at mid-height.
    assert!(
        (t.at(60, 89).a as i32 - 128).abs() <= 6,
        "{:?}",
        t.at(60, 89)
    );
    // Falls off monotonically from the middle outwards: along a row, a column and the diagonal.
    for x in 100..199 {
        assert!(t.at(x + 1, 90).a as i32 <= t.at(x, 90).a as i32 + 1, "{x}");
    }
    for y in 90..179 {
        assert!(
            t.at(100, y + 1).a as i32 <= t.at(100, y).a as i32 + 1,
            "{y}"
        );
    }
    for i in 0..70 {
        assert!(
            t.at(101 + i, 91 + i).a as i32 <= t.at(100 + i, 90 + i).a as i32 + 1,
            "{i}"
        );
    }
    // Symmetric: exactly across the vertical centre line, within a level across the horizontal.
    for y in 0..180 {
        for x in 0..100 {
            assert_eq!(t.at(x, y), t.at(199 - x, y));
        }
    }
    for y in 0..90 {
        for x in 0..200 {
            assert!(near(t.at(x, y), t.at(x, 179 - y), 1));
        }
    }
    // The rounded corner pulls the shadow in.
    assert!(t.at(56, 56).a < t.at(56, 89).a);
}

#[test]
fn shadow_zero_blur_is_sharp() {
    let bounds = r(4.5, 4., 30., 20.);
    let c = Color::new(0., 0., 0., 0.4);
    let a = render(
        &scene_of([shadow(bounds, c, 0., Corners::all(5.)).into()]),
        40,
        30,
        WHITE,
    );
    let b = render(
        &scene_of([rounded(bounds, c, Corners::all(5.)).into()]),
        40,
        30,
        WHITE,
    );
    assert!(a.pixels == b.pixels);
}

#[test]
fn shadow_malformed() {
    let scene = scene_of([
        shadow(r(10., 10., 20., 20.), BLACK, HUGE, Corners::all(HUGE)).into(),
        shadow(
            r(-HUGE, -HUGE, 2. * HUGE, 2. * HUGE),
            Color::new(0., 0., 0., 0.1),
            8.,
            Corners::default(),
        )
        .into(),
        shadow(r(10., 10., 20., 20.), BLACK, INF, Corners::default()).into(),
        shadow(r(10., 10., 20., 20.), BLACK, NAN, Corners::default()).into(),
        shadow(r(10., 10., -20., 20.), BLACK, 4., Corners::default()).into(),
        shadow(r(10., 10., 20., 20.), TRANSPARENT, 4., Corners::default()).into(),
    ]);
    let t = render(&scene, 40, 40, WHITE);
    // Deterministic and in range (nothing NaN-born): the same again.
    let again = render(&scene, 40, 40, WHITE);
    assert!(t.pixels == again.pixels);
    assert!(
        t.pixels
            .iter()
            .all(|p| p.r <= p.a && p.g <= p.a && p.b <= p.a)
    );
}

#[test]
fn monochrome_sprite() {
    let mut atlas = Atlas::new(64);
    let values: Vec<u8> = vec![0, 64, 128, 255, 255, 128, 64, 0, 1, 2, 254, 200];
    let tile = atlas
        .get_or_insert(1, AtlasKind::Alpha, || {
            Some(alpha_bitmap(4, 3, values.clone()))
        })
        .unwrap();
    let red = rgb(0xff0000);
    let check = |t: &RasterTarget, ox: i32, oy: i32, c: Color, under: Pixel| {
        for y in 0..3 {
            for x in 0..4 {
                let cov = values[(y * 4 + x) as usize] as f32 / 255.0;
                let expected = blend_over(under, PremulColor::from_color(c), cov);
                assert!(
                    near(t.at(ox + x, oy + y), expected, 1),
                    "{x},{y} {:?}",
                    t.at(ox + x, oy + y)
                );
            }
        }
    };
    let mut s = MonochromeSprite {
        bounds: r(5., 7., 4., 3.),
        mask: everywhere(),
        color: red,
        tile,
    };
    let (t, stats) = render_full(
        &scene_of([s.into()]),
        16,
        16,
        TRANSPARENT,
        Some(&atlas),
        None,
    );
    assert_eq!(stats.pixels_touched, 12);
    check(&t, 5, 7, red, NONE);
    assert_eq!(t.at(8, 7), px(255, 0, 0, 255)); // full coverage: the colour itself
    assert_eq!(t.at(5, 7), NONE);
    assert_eq!(t.at(4, 7), NONE);
    assert_eq!(t.at(9, 7), NONE);
    // A fractional origin is rounded to whole pixels; a translucent colour blends.
    s.bounds = r(5.4, 6.6, 4., 3.);
    s.color = Color::new(0., 0., 1., 0.5);
    let ts = render_atlas(&scene_of([s.into()]), 16, 16, WHITE, &atlas);
    check(
        &ts,
        5,
        7,
        Color::new(0., 0., 1., 0.5),
        px(255, 255, 255, 255),
    );
    // Partly outside the target: cut, no panic.
    let mut a = s;
    a.bounds = r(-2., -1., 4., 3.);
    let mut b = s;
    b.bounds = r(14., 15., 4., 3.);
    render_atlas(&scene_of([a.into(), b.into()]), 16, 16, WHITE, &atlas);
}

#[test]
fn monochrome_sprite_at_page_edge() {
    // A 62-wide tile fills a 64-texel page up to its padding column; a malformed tile reaching
    // past the page's edge (or before its start) is cut to the texels that exist.
    let mut atlas = Atlas::new(64);
    let tile = atlas
        .get_or_insert(7, AtlasKind::Alpha, || {
            Some(alpha_bitmap(62, 2, vec![255; 124]))
        })
        .unwrap();
    assert_eq!(tile.x + tile.width, 63);
    let colour = atlas
        .get_or_insert(8, AtlasKind::Color, || {
            Some(color_bitmap(1, 1, &[px(1, 2, 3, 255)]))
        })
        .unwrap();
    let page_width = atlas.pages()[tile.page as usize].width;
    let mut s = MonochromeSprite {
        mask: everywhere(),
        color: BLACK,
        tile,
        bounds: r(0., 0., 10., 2.),
    };
    s.tile.x = page_width - 4; // texels 60..63: three of the bitmap, then the padding column
    s.tile.width = 10;
    let first = s;
    s.tile.x = -3; // texels −3..6 of which 0..6 exist: drawn from x = 3 on
    s.bounds = r(0., 4., 10., 2.);
    let second = s;
    s.tile.page = 99; // no such page
    let third = s;
    let mut wrong_kind = s;
    wrong_kind.tile = colour; // a Color page
    wrong_kind.bounds = r(0., 8., 1., 1.);
    let scene = scene_of([first.into(), second.into(), third.into(), wrong_kind.into()]);
    let t = render_atlas(&scene, 12, 10, TRANSPARENT, &atlas);
    for x in 0..12 {
        assert_eq!(
            t.at(x, 0),
            if x < 3 { px(0, 0, 0, 255) } else { NONE },
            "{x}"
        );
        let want = if x > 3 && x < 10 {
            px(0, 0, 0, 255)
        } else {
            NONE
        };
        assert_eq!(t.at(x, 4), want, "{x}");
    }
    assert_eq!(t.at(0, 8), NONE);
}

#[test]
fn color_sprite_bilinear() {
    let mut atlas = Atlas::new(64);
    let tex = [
        px(255, 0, 0, 255),
        px(0, 255, 0, 255),
        px(0, 0, 255, 255),
        px(255, 255, 255, 255),
    ];
    let tile = atlas
        .get_or_insert(3, AtlasKind::Color, || Some(color_bitmap(2, 2, &tex)))
        .unwrap();
    let s = ColorSprite {
        bounds: r(10., 10., 20., 20.),
        mask: everywhere(),
        tile,
        ..Default::default()
    };
    // 1:1 next to it: the texels themselves.
    let mut one = s;
    one.bounds = r(40., 10., 2., 2.);
    let t = render_atlas(
        &scene_of([s.into(), one.into()]),
        50,
        40,
        TRANSPARENT,
        &atlas,
    );
    assert_eq!(t.at(10, 10), tex[0]);
    assert_eq!(t.at(29, 10), tex[1]);
    assert_eq!(t.at(10, 29), tex[2]);
    assert_eq!(t.at(29, 29), tex[3]);
    assert_eq!(t.at(40, 10), tex[0]);
    assert_eq!(t.at(41, 10), tex[1]);
    assert_eq!(t.at(40, 11), tex[2]);
    assert_eq!(t.at(41, 11), tex[3]);
    assert_eq!(t.at(9, 10), NONE);
    assert_eq!(t.at(30, 30), NONE);
    for y in 10..30 {
        for x in 10..30 {
            let expected = bilinear_reference(
                &tex,
                ((x - 10) as f64 + 0.5) / 10.0,
                ((y - 10) as f64 + 0.5) / 10.0,
            );
            assert!(near(t.at(x, y), expected, 1), "{x},{y}");
        }
    }
}

#[test]
fn color_sprite_opacity_and_grey() {
    let mut atlas = Atlas::new(64);
    let tile = atlas
        .get_or_insert(4, AtlasKind::Color, || {
            Some(color_bitmap(1, 1, &[px(255, 0, 0, 255)]))
        })
        .unwrap();
    let base = ColorSprite {
        mask: everywhere(),
        tile,
        ..Default::default()
    };
    let half = ColorSprite {
        bounds: r(0., 0., 4., 4.),
        opacity: 0.5,
        ..base
    };
    let grey = ColorSprite {
        bounds: r(4., 0., 4., 4.),
        grayscale: true,
        ..base
    };
    let nan = ColorSprite {
        bounds: r(8., 0., 4., 4.),
        opacity: NAN,
        grayscale: true,
        ..base
    };
    // Fractional bounds: the edge pixels are covered in part.
    let fractional = ColorSprite {
        bounds: r(12.5, 0., 3., 4.),
        ..base
    };
    let scene = scene_of([half.into(), grey.into(), nan.into(), fractional.into()]);
    let t = render_atlas(&scene, 16, 4, TRANSPARENT, &atlas);
    assert!(near(t.at(1, 1), px(128, 0, 0, 128), 1));
    assert!(near(t.at(5, 1), px(54, 54, 54, 255), 1)); // Rec. 709 luma of red
    assert_eq!(t.at(9, 1), NONE);
    assert!(near(t.at(12, 1), px(128, 0, 0, 128), 2));
    assert_eq!(t.at(13, 1), px(255, 0, 0, 255));
    assert!(near(t.at(15, 1), px(128, 0, 0, 128), 2));
}

#[test]
fn picture_copy_and_source() {
    let pixels: Vec<Pixel> = (0..4)
        .flat_map(|y| (0..4).map(move |x| px(x * 60, y * 60, 0, 255)))
        .collect();
    let image = ImageData::new(4, 4, pixels.clone());
    let p = Picture {
        mask: everywhere(),
        image: Some(image),
        bounds: r(1., 1., 4., 4.),
        ..Default::default()
    };
    let q = Picture {
        bounds: r(10., 1., 2., 2.),
        source: r(2., 1., 2., 2.),
        ..p.clone()
    };
    let t = render(&scene_of([p.into(), q.into()]), 14, 6, TRANSPARENT);
    for y in 0..4 {
        for x in 0..4 {
            assert_eq!(t.at(1 + x, 1 + y), pixels[(y * 4 + x) as usize]);
        }
    }
    assert_eq!(t.at(10, 1), pixels[4 + 2]);
    assert_eq!(t.at(11, 2), pixels[2 * 4 + 3]);
    assert_eq!(t.at(0, 0), NONE);
    assert_eq!(t.at(12, 1), NONE);
}

#[test]
fn picture_rounded_corners() {
    // A 2×2 white image stretched over 40×40 with radius 20: a disc.
    let p = Picture {
        mask: everywhere(),
        image: Some(ImageData::new(2, 2, vec![px(255, 255, 255, 255); 4])),
        bounds: r(0., 0., 40., 40.),
        corner_radii: Corners::all(20.),
        opacity: 0.75,
        ..Default::default()
    };
    let t = render(&scene_of([p.clone().into()]), 40, 40, TRANSPARENT);
    assert_eq!(t.at(0, 0), NONE);
    assert_eq!(t.at(39, 39), NONE);
    assert!(near(t.at(20, 20), px(191, 191, 191, 191), 1));
    assert!(near(t.at(0, 20), px(191, 191, 191, 191), 1));
    for y in 0..40 {
        for x in 0..40 {
            assert_eq!(t.at(x, y), t.at(39 - x, 39 - y));
        }
    }
    // The disc's area: π r² × 0.75 of coverage.
    let expected = PI * 400. * 0.75;
    assert!((alpha_sum(&t) - expected).abs() < 2., "{}", alpha_sum(&t));
    // Greyscale of a premultiplied translucent colour keeps it premultiplied.
    let grey = Picture {
        image: Some(ImageData::new(1, 1, vec![px(0, 128, 0, 128)])),
        corner_radii: Corners::default(),
        opacity: 1.,
        grayscale: true,
        bounds: r(0., 0., 4., 4.),
        ..p
    };
    let tg = render(&scene_of([grey.into()]), 4, 4, TRANSPARENT);
    assert!(near(tg.at(1, 1), px(92, 92, 92, 128), 1));
}

#[test]
fn picture_malformed() {
    let base = Picture {
        mask: everywhere(),
        bounds: r(0., 0., 8., 8.),
        ..Default::default()
    };
    // No pixels for its size.
    let mut broken = ImageData::new(0, 0, Vec::new());
    let data = Arc::get_mut(&mut broken).unwrap();
    data.width = 4;
    data.height = 4;
    let white = ImageData::new(2, 2, vec![px(255, 255, 255, 255); 4]);
    let pictures = [
        base.clone(), // no image
        Picture {
            image: Some(broken),
            ..base.clone()
        },
        Picture {
            image: Some(white.clone()),
            source: r(5., 5., 2., 2.), // outside the image
            ..base.clone()
        },
        Picture {
            image: Some(white.clone()),
            source: r(0., 0., 2., 2.),
            bounds: r(0., 0., 0., 8.), // no width
            ..base.clone()
        },
        Picture {
            image: Some(white),
            bounds: r(0., 0., HUGE, HUGE),
            corner_radii: Corners::all(HUGE),
            opacity: 0., // invisible
            ..base
        },
    ];
    let (t, stats) = render_full(
        &scene_of(pictures.into_iter().map(Primitive::from)),
        8,
        8,
        TRANSPARENT,
        None,
        None,
    );
    assert_eq!(stats.primitives, 0);
    assert!(t.pixels.iter().all(|q| *q == NONE));
}

#[test]
fn path_area() {
    let rows: [(&str, f64, f64); 4] = [
        ("circle", PI * 20. * 20., 0.01),
        ("triangle", 3200., 0.002),
        ("square", 100., 0.002),
        ("lens", 2. / 3. * 40. * 20., 0.01),
    ];
    for (shape, area, tolerance) in rows {
        let mut b = PathBuilder::new();
        match shape {
            "circle" => b.arc_to(pt(50., 50.), 20., 0., 2. * std::f32::consts::PI),
            "triangle" => {
                b.move_to(pt(10., 10.));
                b.line_to(pt(90., 10.));
                b.line_to(pt(10., 90.));
            }
            "square" => {
                b.move_to(pt(10.5, 10.5));
                b.line_to(pt(20.5, 10.5));
                b.line_to(pt(20.5, 20.5));
                b.line_to(pt(10.5, 20.5));
            }
            _ => {
                // Between y = 50 and a parabola through (30, 50), (50, 30), (70, 50).
                b.move_to(pt(30., 50.));
                b.quad_to(pt(50., 10.), pt(70., 50.));
            }
        }
        let t = render(
            &scene_of([b.build(rgb(0), everywhere()).into()]),
            100,
            100,
            TRANSPARENT,
        );
        let sum = alpha_sum(&t);
        assert!(
            (sum - area).abs() <= area * tolerance,
            "{shape}: {sum} vs {area}"
        );
        if shape == "square" {
            assert_eq!(t.at(15, 15), px(0, 0, 0, 255));
            assert!(near(t.at(10, 15), px(0, 0, 0, 128), 2));
            assert!(near(t.at(10, 10), px(0, 0, 0, 64), 2)); // a quarter: coverage is area
            assert_eq!(t.at(9, 15), NONE);
        }
    }
}

#[test]
fn path_winding() {
    let square = |b: &mut PathBuilder, l: f32, t: f32, ri: f32, bottom: f32, clockwise: bool| {
        b.move_to(pt(l, t));
        if clockwise {
            b.line_to(pt(ri, t));
            b.line_to(pt(ri, bottom));
            b.line_to(pt(l, bottom));
        } else {
            b.line_to(pt(l, bottom));
            b.line_to(pt(ri, bottom));
            b.line_to(pt(ri, t));
        }
        b.close();
    };
    // Same direction twice: covered once where they overlap.
    let mut same = PathBuilder::new();
    square(&mut same, 0., 0., 20., 20., true);
    square(&mut same, 10., 10., 30., 30., true);
    // A hole of the opposite direction stays empty.
    let mut hole = PathBuilder::new();
    square(&mut hole, 40., 0., 70., 30., true);
    square(&mut hole, 50., 10., 60., 20., false);
    let blue = Color::new(0., 0., 1., 0.5);
    let scene = scene_of([
        same.build(blue, everywhere()).into(),
        hole.build(BLACK, everywhere()).into(),
    ]);
    let t = render(&scene, 72, 32, TRANSPARENT);
    assert_eq!(t.at(15, 15), t.at(5, 5));
    assert_eq!(
        t.at(15, 15),
        blend_over(NONE, PremulColor::from_color(blue), 1.)
    );
    assert_eq!(t.at(55, 15), NONE);
    assert_eq!(t.at(45, 15), px(0, 0, 0, 255));
}

fn path(points: Vec<Point>, ends: Vec<u32>, bounds: Rect, color: Color) -> PathPrimitive {
    PathPrimitive {
        mask: everywhere(),
        color,
        bounds,
        points,
        contour_ends: ends,
        fill_rule: FillRule::NonZero,
    }
}

#[test]
fn path_malformed() {
    let bounds = r(0., 0., 10., 10.);
    let nan = path(
        vec![pt(0., 0.), pt(NAN, 5.), pt(10., 10.)],
        vec![],
        bounds,
        BLACK,
    );
    let two = path(vec![pt(0., 0.), pt(10., 10.)], vec![], bounds, BLACK);
    let far = path(
        vec![pt(-HUGE, 0.), pt(HUGE, 0.), pt(0., HUGE)],
        vec![],
        r(-HUGE, 0., 2. * HUGE, HUGE),
        Color::new(1., 0., 0., 1.),
    );
    // Past the end, then backwards.
    let ends = path(
        vec![pt(2., 2.), pt(8., 2.), pt(8., 8.), pt(2., 8.)],
        vec![9, 2],
        r(2., 2., 6., 6.),
        rgb(0x00ff00),
    );
    let t = render(
        &scene_of([nan.into(), two.into(), far.into(), ends.into()]),
        12,
        12,
        TRANSPARENT,
    );
    assert_eq!(t.at(5, 5), px(0, 255, 0, 255));
    assert!(
        t.pixels
            .iter()
            .all(|p| p.r <= p.a && p.g <= p.a && p.b <= p.a)
    );
}

/// Two squares wound the same way, one inside the other: non-zero fills the inner one, even-odd
/// leaves it a hole.
#[test]
fn path_fill_rule() {
    let points = [
        (2., 2.),
        (18., 2.),
        (18., 18.),
        (2., 18.),
        (6., 6.),
        (14., 6.),
        (14., 14.),
        (6., 14.),
    ];
    let mut squares = path(
        points.iter().map(|&(x, y)| pt(x, y)).collect(),
        vec![4, 8],
        r(2., 2., 16., 16.),
        BLACK,
    );
    let filled = render(&scene_of([squares.clone().into()]), 20, 20, TRANSPARENT);
    squares.fill_rule = FillRule::EvenOdd;
    let holed = render(&scene_of([squares.into()]), 20, 20, TRANSPARENT);
    assert_eq!(filled.at(10, 10), px(0, 0, 0, 255));
    assert_eq!(holed.at(10, 10), NONE);
    assert_eq!(holed.at(4, 10), px(0, 0, 0, 255));
    assert_eq!(holed.at(4, 10), filled.at(4, 10));
}

/// The pixels a path is evaluated at: its whole pixels inside the target, none for a path that is
/// not drawn (too few points, transparent, outside the target, a NaN).
#[test]
fn path_pixels_touched() {
    let square = path(
        vec![pt(2., 2.), pt(18., 2.), pt(18., 18.), pt(2., 18.)],
        vec![],
        r(2., 2., 16., 16.),
        BLACK,
    );
    let mut two = square.clone();
    two.points.truncate(2);
    let mut clear = square.clone();
    clear.color = Color::new(0., 0., 0., 0.);
    let mut outside = square.clone();
    for q in &mut outside.points {
        q.x += 100.;
    }
    outside.bounds = r(102., 2., 16., 16.);
    let mut nan = square.clone();
    nan.points[3].y = NAN;
    for (name, p, touched) in [
        ("drawn", square, 16 * 16),
        ("two points", two, 0),
        ("transparent", clear, 0),
        ("outside the target", outside, 0),
        ("a NaN", nan, 0),
    ] {
        let (_, stats) = render_full(&scene_of([p.into()]), 20, 20, WHITE, None, None);
        assert_eq!(stats.pixels_touched, touched, "{name}");
    }
}

#[test]
fn straight_underline() {
    let rows: [(&str, f32, f32, [i32; 8]); 5] = [
        ("1px", 1., 14., [0, 0, 0, 0, 0, 255, 0, 0]),
        ("2px", 2., 14., [0, 0, 0, 0, 255, 255, 0, 0]),
        ("1.5px", 1.5, 14., [0, 0, 0, 0, 128, 255, 0, 0]),
        ("half-pixel bottom", 1., 14.5, [0, 0, 0, 0, 0, 128, 128, 0]),
        (
            "thicker than the bounds",
            10.,
            14.,
            [0, 0, 255, 255, 255, 255, 0, 0],
        ),
    ];
    for (name, thickness, bottom, alpha_per_row) in rows {
        let u = Underline {
            bounds: Rect::from_ltrb(4., 10., 40., bottom),
            mask: everywhere(),
            color: BLACK,
            thickness,
            wavy: false,
        };
        let t = render(&scene_of([u.into()]), 44, 20, TRANSPARENT);
        for (i, want) in alpha_per_row.iter().enumerate() {
            let y = 8 + i as i32;
            for x in 4..40 {
                assert!((t.at(x, y).a as i32 - want).abs() <= 2, "{name}: row {y}");
            }
            assert_eq!(t.at(3, y), NONE);
            assert_eq!(t.at(40, y), NONE);
        }
    }
}

#[test]
fn wavy_underline() {
    let u = Underline {
        bounds: r(10., 10., 60., 5.),
        mask: everywhere(),
        color: rgb(0xe63946),
        thickness: 1.,
        wavy: true,
    };
    let t = render(&scene_of([u.into()]), 80, 24, TRANSPARENT);
    let mut lowest = 100f64;
    let mut highest = -100f64;
    for x in 0..80 {
        let mut ink = 0.0f64;
        let mut weighted = 0.0f64;
        for y in 0..24 {
            let p = t.at(x, y);
            if !(10..15).contains(&y) || !(10..70).contains(&x) {
                assert_eq!(p, NONE); // all ink within the bounds
                continue;
            }
            ink += p.a as f64;
            weighted += p.a as f64 * (y as f64 + 0.5);
        }
        if !(10..70).contains(&x) {
            continue;
        }
        assert!(ink >= 200., "{x}"); // no gaps
        let centre = weighted / ink;
        lowest = lowest.min(centre);
        highest = highest.max(centre);
        // Period 4 × thickness.
        if x + 4 < 70 {
            for y in 10..15 {
                assert!((t.at(x, y).a as i32 - t.at(x + 4, y).a as i32).abs() <= 2);
            }
        }
    }
    // It waves: the stroke's centre moves by most of the free height.
    assert!(highest - lowest > 2., "{lowest}..{highest}");
}

#[test]
fn mask_clipping() {
    // (mask, the pixels expected solid: x, y, w, h; all others untouched)
    let rows = [
        ("whole", r(0., 0., 100., 100.), Some((10, 10, 20, 20))),
        ("half", r(0., 0., 20., 100.), Some((10, 10, 10, 20))),
        (
            "snapped outwards",
            Rect::from_ltrb(12.3, 14.9, 17.2, 15.1),
            Some((12, 14, 6, 2)),
        ),
        ("zero width", r(15., 0., 0., 100.), None),
        ("zero height", r(0., 15., 100., 0.), None),
        ("negative", r(20., 20., -5., -5.), None),
        ("apart", r(50., 50., 10., 10.), None),
        ("NaN", r(NAN, 0., 100., 100.), None),
    ];
    for (name, mask, drawn) in rows {
        let mut q = quad(r(10., 10., 20., 20.), rgb(0xffffff));
        q.mask = ContentMask::new(mask);
        let mut s = shadow(
            r(10., 10., 20., 20.),
            Color::new(0., 0., 0., 0.),
            4.,
            Corners::default(),
        );
        s.mask = ContentMask::new(mask); // transparent: never drawn
        let (t, stats) = render_full(
            &scene_of([q.into(), s.into()]),
            40,
            40,
            TRANSPARENT,
            None,
            None,
        );
        assert_eq!(stats.primitives, usize::from(drawn.is_some()), "{name}");
        for y in 0..40 {
            for x in 0..40 {
                let inside = drawn.is_some_and(|(dx, dy, dw, dh)| {
                    x >= dx && x < dx + dw && y >= dy && y < dy + dh
                });
                let want = if inside { px(255, 255, 255, 255) } else { NONE };
                assert_eq!(t.at(x, y), want, "{name} {x},{y}");
            }
        }
    }
}

fn damage_scene() -> Scene {
    scene_of([
        shadow(r(10., 10., 40., 30.), BLACK, 12., Corners::all(6.)).into(),
        quad_with(
            r(10., 10., 40., 30.),
            rgb(0xf1faee),
            Corners::all(6.),
            Edges::all(1.),
            rgb(0x1d3557),
        )
        .into(),
        quad(r(55., 5., 10., 10.), rgb(0xe63946)).into(),
    ])
}

#[test]
fn damage_clipping() {
    let scene = damage_scene();
    let full = render(&scene, 70, 50, rgb(0xa8dadc));
    // Over a frame of another colour, only the damaged pixels (snapped outwards) change, and they
    // are the same as in the full frame.
    let damage = Rect::from_ltrb(20.5, 0.2, 48.7, 25.);
    let mut part = RasterTarget::new(70, 50);
    part.fill(px(1, 2, 3, 4));
    let atlas = Atlas::default();
    let mut renderer = RasterRenderer::new();
    let stats = renderer.render_target(&scene, &atlas, &mut part, rgb(0xa8dadc), Some(damage));
    assert_eq!(stats.primitives, 2); // the small quad is outside the damage
    for y in 0..50 {
        for x in 0..70 {
            let damaged = (20..49).contains(&x) && (0..25).contains(&y);
            assert_eq!(
                part.at(x, y),
                if damaged {
                    full.at(x, y)
                } else {
                    px(1, 2, 3, 4)
                }
            );
        }
    }
    // A damage of no area, or outside the target, changes nothing.
    let mut untouched = part.clone();
    renderer.render_target(
        &scene,
        &atlas,
        &mut untouched,
        WHITE,
        Some(r(10., 10., 0., 5.)),
    );
    renderer.render_target(
        &scene,
        &atlas,
        &mut untouched,
        WHITE,
        Some(r(100., 100., 10., 10.)),
    );
    assert!(untouched.pixels == part.pixels);
}

/// Memory the renderer does not own (a window's buffer): rows `stride` pixels apart, wider than
/// the frame. The frame's pixels are those of a RasterTarget's — the damaged ones only, the rest
/// as they were — and the padding at each row's end is never touched.
#[test]
fn view_with_stride() {
    let scene = damage_scene();
    let (w, h) = (70, 50);
    let full = render(&scene, w, h, rgb(0xa8dadc));
    for padding in [0usize, 1, 7, 64] {
        for partial in [false, true] {
            let stride = w as usize + padding;
            let sentinel = px(9, 8, 7, 6);
            let mut memory = vec![sentinel; stride * h as usize];
            let damage = partial.then(|| Rect::from_ltrb(20.5, 0.2, 48.7, 25.));
            let atlas = Atlas::default();
            let mut view = RasterView {
                data: &mut memory,
                width: w,
                height: h,
                stride,
            };
            let stats =
                RasterRenderer::new().render(&scene, &atlas, &mut view, rgb(0xa8dadc), damage);
            assert_eq!(stats.primitives, if partial { 2 } else { 3 });
            for y in 0..h {
                for x in 0..stride as i32 {
                    let got = memory[y as usize * stride + x as usize];
                    let drawn = x < w && (!partial || ((20..49).contains(&x) && y < 25));
                    let want = if drawn { full.at(x, y) } else { sentinel };
                    assert_eq!(got, want, "padding {padding}, partial {partial}: {x},{y}");
                }
            }
        }
    }
}

/// A view whose rows overlap (stride under its width), or of no size or memory: nothing is drawn.
#[test]
fn malformed_view_draws_nothing() {
    let scene = scene_of([quad(r(0., 0., 20., 20.), rgb(0xe63946)).into()]);
    let sentinel = px(9, 8, 7, 6);
    let atlas = Atlas::default();
    let mut renderer = RasterRenderer::new();
    for (w, h, stride, len) in [
        (20, 20, 19, 400),
        (0, 20, 20, 400),
        (20, 0, 20, 400),
        (20, 20, 20, 399),
    ] {
        let mut memory = vec![sentinel; len];
        let mut view = RasterView {
            data: &mut memory,
            width: w,
            height: h,
            stride,
        };
        assert_eq!(
            renderer
                .render(&scene, &atlas, &mut view, WHITE, None)
                .primitives,
            0
        );
        assert!(memory.iter().all(|p| *p == sentinel));
    }
    // A target whose pixels are fewer than its size: nothing drawn (never past its end).
    let mut torn = RasterTarget {
        width: 20,
        height: 20,
        pixels: vec![sentinel; 399],
    };
    assert_eq!(
        renderer
            .render_target(&scene, &atlas, &mut torn, WHITE, None)
            .primitives,
        0
    );
    assert!(torn.pixels.iter().all(|p| *p == sentinel));
}

#[test]
fn primitives_outside_or_malformed() {
    let mut gradient = quad(r(-50., 0., 20., 20.), WHITE);
    gradient.background = Background::linear(NAN, WHITE, BLACK);
    let underline = Underline {
        mask: everywhere(),
        color: BLACK,
        bounds: r(0., 0., 10., 3.),
        thickness: 0.,
        wavy: false,
    };
    let scene = scene_of([
        quad(r(-100., -100., 50., 50.), WHITE).into(),
        quad(r(200., 10., 50., 50.), WHITE).into(),
        quad(r(10., 10., -5., 5.), WHITE).into(),
        quad(r(10., 10., 5., 0.), WHITE).into(),
        quad(r(NAN, 10., 5., 5.), WHITE).into(),
        quad(r(10., NAN, 5., 5.), WHITE).into(),
        quad(r(HUGE, HUGE, HUGE, HUGE), WHITE).into(),
        quad(r(10., 10., 5., 5.), TRANSPARENT).into(),
        quad_with(
            r(10., 10., 5., 5.),
            TRANSPARENT,
            Corners::default(),
            Edges::all(1.),
            TRANSPARENT,
        )
        .into(),
        quad(r(10., 10., 5., 5.), Color::new(NAN, NAN, NAN, NAN)).into(),
        gradient.into(),
        underline.into(),
        Underline {
            thickness: NAN,
            wavy: true,
            ..underline
        }
        .into(),
    ]);
    let (t, stats) = render_full(&scene, 64, 64, TRANSPARENT, None, None);
    assert_eq!(stats.primitives, 0);
    assert_eq!(stats.pixels_touched, 0);
    assert!(t.pixels.iter().all(|p| *p == NONE));
    // A NaN gradient angle and inf/NaN borders inside the target: drawn, nothing NaN-born.
    gradient.bounds = r(0., 0., 20., 20.);
    let odd = scene_of([
        gradient.into(),
        quad_with(
            r(20., 0., 20., 20.),
            WHITE,
            Corners::all(INF),
            Edges::new(INF, NAN, -1., 2.),
            BLACK,
        )
        .into(),
    ]);
    let to = render(&odd, 40, 20, TRANSPARENT);
    assert_eq!(to.at(10, 10), px(255, 255, 255, 255)); // the start colour
    assert_eq!(to.at(30, 10), px(0, 0, 0, 255)); // all border
}

#[test]
fn huge_quad_stays_exact() {
    // A quad (and a shadow) far larger than the target: every pixel is exact, as if it were small.
    let scene = scene_of([
        shadow(
            r(-1e7, -1e7, 2e7, 2e7),
            Color::new(0., 0., 0., 1.),
            10.,
            Corners::all(1e6),
        )
        .into(),
        quad_with(
            r(-1e7, -3e7, 4e7, 3e7 + 20.),
            rgb(0x457b9d),
            Corners::all(5e6),
            Edges::all(2.),
            rgb(0xe63946),
        )
        .into(),
    ]);
    let t = render(&scene, 50, 40, TRANSPARENT);
    for x in 0..50 {
        for y in 0..18 {
            assert_eq!(t.at(x, y), opaque_pixel(rgb(0x457b9d)));
        }
        assert_eq!(t.at(x, 18), opaque_pixel(rgb(0xe63946)));
        assert_eq!(t.at(x, 19), opaque_pixel(rgb(0xe63946)));
        assert_eq!(t.at(x, 20).a, 255); // the shadow, deep inside: alpha 1 exactly
    }
}

#[test]
fn occlusion_changes_nothing() {
    // What an opaque quad paints over later is skipped. The same frame with those quads a hair
    // below opaque (still alpha 255 once in bytes, but hiding nothing) draws everything: the
    // pixels must agree (within a level at the covers' anti-aliased edges).
    let mut atlas = Atlas::new(128);
    let glyph = atlas
        .get_or_insert(9, AtlasKind::Alpha, || {
            Some(alpha_bitmap(
                9,
                12,
                (0..108).map(|i| ((i * 53) % 256) as u8).collect(),
            ))
        })
        .unwrap();
    let build = |cover_alpha: f32| {
        let mut scene = Scene::new();
        let cover = |scene: &mut Scene, mut q: Quad| {
            q.background.color.a = cover_alpha;
            q.background.color2.a = cover_alpha;
            scene.insert(q);
        };
        scene.insert(quad(r(0., 0., 200., 150.), rgb(0x3a86ff)));
        scene.insert(shadow(
            r(30., 20., 120., 90.),
            BLACK,
            16.,
            Corners::all(10.),
        ));
        for i in 0..40 {
            scene.insert(quad_with(
                r(
                    (5 + (i * 37) % 170) as f32,
                    (3 + (i * 23) % 130) as f32,
                    24.5,
                    13.,
                ),
                Color::new(1., 0.4, 0.1, 0.6),
                Corners::all(3.),
                Edges::all(1.),
                rgb(0xffbe0b),
            ));
            scene.insert(MonochromeSprite {
                bounds: r(((i * 29) % 190) as f32, ((i * 17) % 140) as f32, 9., 12.),
                mask: everywhere(),
                color: rgb(0xfb5607),
                tile: glyph,
            });
        }
        let mut b = PathBuilder::new();
        b.arc_to(pt(100., 75.), 50., 0., 6.);
        scene.insert(b.build(Color::new(0.5, 1., 0.5, 0.5), everywhere()));
        // The covers: a plain one at fractional bounds, rounded with a border, a gradient of one
        // colour, one cut by its mask, one exactly on tile lines.
        cover(&mut scene, quad(r(20.3, 17.6, 71.2, 45.9), rgb(0x8338ec)));
        cover(
            &mut scene,
            quad_with(
                r(90., 60., 80., 70.),
                rgb(0x06d6a0),
                Corners::new(14., 3., 20., 0.),
                Edges::new(2., 5., 1., 0.),
                Color::new(0., 0., 0., 0.5),
            ),
        );
        let mut g = quad(r(5., 90., 60., 50.), WHITE);
        g.background = Background::linear(30., rgb(0xef476f), rgb(0xef476f));
        cover(&mut scene, g);
        let mut masked = quad(r(-50., -50., 400., 400.), rgb(0x073b4c));
        masked.mask = ContentMask::new(r(130.5, 3.2, 50., 40.));
        cover(&mut scene, masked);
        cover(&mut scene, quad(r(160., 96., 32., 48.), rgb(0x118ab2)));
        // Drawn after the covers, so over them.
        for i in 0..10 {
            scene.insert(rounded(
                r((10 + i * 18) as f32, 70., 12., 12.),
                Color::new(1., 1., 1., 0.5),
                Corners::all(6.),
            ));
        }
        scene
    };
    let covered = build(1.);
    let drawn_all = build(0.99999994);
    let (a, covered_stats) = render_full(&covered, 200, 150, WHITE, Some(&atlas), None);
    let (b, all_stats) = render_full(&drawn_all, 200, 150, WHITE, Some(&atlas), None);
    assert!(covered_stats.primitives < all_stats.primitives); // it did skip something
    assert!(covered_stats.pixels_touched < all_stats.pixels_touched);
    for y in 0..150 {
        for x in 0..200 {
            assert!(
                near(a.at(x, y), b.at(x, y), 1),
                "{x},{y} {:?} vs {:?}",
                a.at(x, y),
                b.at(x, y)
            );
        }
    }
    // With a damage rectangle too.
    let damage = Rect::from_ltrb(37.5, 41., 151., 133.2);
    let (ad, _) = render_full(&covered, 200, 150, WHITE, Some(&atlas), Some(damage));
    let (bd, _) = render_full(&drawn_all, 200, 150, WHITE, Some(&atlas), Some(damage));
    for y in 41..134 {
        for x in 37..151 {
            assert!(near(ad.at(x, y), bd.at(x, y), 1));
        }
    }
}

#[test]
fn replayed_rows_match_computed() {
    // Rows of a quad's straight middle are replayed from the first one, the lower rows of a
    // vertically symmetric quad or shadow from the upper ones. A damage rectangle over the lower
    // half alone leaves nothing to replay from: those rows are computed, and must be the same.
    let first = quad_with(
        r(4., 4., 50., 36.),
        Color::new(0.9, 0.3, 0.2, 0.7),
        Corners::new(9., 4., 4., 9.),
        Edges::new(3., 1., 3., 2.),
        Color::new(0.1, 0.1, 0.5, 0.8),
    );
    let scene = scene_of([
        first.into(),
        quad_with(
            r(60.5, 4., 40., 31.),
            rgb(0x2a9d8f),
            Corners::all(15.5),
            Edges::all(1.5),
            rgb(0xe9c46a),
        )
        .into(),
        shadow(
            r(20., 50., 70., 30.),
            Color::new(0., 0., 0., 0.6),
            14.,
            Corners::new(12., 5., 5., 12.),
        )
        .into(),
        shadow(
            r(5., 85., 40., 10.),
            Color::new(0., 0., 0., 0.6),
            6.,
            Corners::new(2., 5., 0., 1.),
        )
        .into(), // not symmetric
        shadow(
            r(100.5, 50., 40., 31.),
            Color::new(0.2, 0., 0.4, 0.8),
            9.,
            Corners::all(8.),
        )
        .into(),
        rounded(r(110., 4., 30., 40.), rgb(0xf4a261), Corners::all(6.)).into(),
    ]);
    let whole = render(&scene, 150, 100, WHITE);
    for damage in [
        Rect::from_ltrb(0., 22., 150., 100.),
        Rect::from_ltrb(0., 66., 150., 100.),
        Rect::from_ltrb(0., 0., 150., 30.),
    ] {
        let (part, _) = render_full(&scene, 150, 100, WHITE, None, Some(damage));
        for y in damage.top() as i32..damage.bottom() as i32 {
            for x in 0..150 {
                assert_eq!(part.at(x, y), whole.at(x, y));
            }
        }
    }
    // And the mirrored halves of a quad alone are the same, row for row.
    let single = render(&scene_of([first.into()]), 60, 44, WHITE);
    for y in 0..18 {
        for x in 0..60 {
            assert_eq!(single.at(x, 4 + y), single.at(x, 39 - y));
        }
    }
}

#[test]
fn deterministic() {
    let mut atlas = Atlas::new(128);
    let glyph = atlas
        .get_or_insert(5, AtlasKind::Alpha, || {
            Some(alpha_bitmap(
                7,
                9,
                (0..63).map(|i| ((i * 37) % 256) as u8).collect(),
            ))
        })
        .unwrap();
    let mut g = quad_with(
        r(20.3, 15.7, 60., 40.),
        WHITE,
        Corners::new(4., 9., 0., 2.),
        Edges::new(1., 2., 3., 0.5),
        Color::new(0.2, 0.3, 0.9, 0.7),
    );
    g.background = Background::linear(
        33.,
        Color::new(1., 0.8, 0., 0.9),
        Color::new(0.1, 0.6, 0.3, 1.),
    );
    let mut scene = scene_of([
        shadow(
            r(20.3, 15.7, 60., 40.),
            Color::new(0., 0., 0., 0.3),
            9.,
            Corners::new(4., 9., 0., 2.),
        )
        .into(),
        g.into(),
    ]);
    for i in 0..5 {
        scene.insert(MonochromeSprite {
            bounds: r(25. + 8. * i as f32, 30., 7., 9.),
            mask: ContentMask::new(r(22., 20., 40.5, 30.)),
            color: Color::new(0.1, 0.1, 0.1, 0.85),
            tile: glyph,
        });
    }
    let mut b = PathBuilder::new();
    b.arc_to(pt(70., 60.), 13.3, 0.3, 5.1);
    scene.insert(b.build(Color::new(0.8, 0.1, 0.4, 0.6), everywhere()));
    scene.insert(Underline {
        bounds: r(25., 42., 40., 3.5),
        mask: everywhere(),
        color: rgb(0xd62828),
        wavy: true,
        thickness: 1.25,
    });
    let (a, s1) = render_full(&scene, 100, 80, rgb(0xfafafa), Some(&atlas), None);
    let (b2, s2) = render_full(&scene, 100, 80, rgb(0xfafafa), Some(&atlas), None);
    assert!(a.pixels == b2.pixels);
    assert_eq!(s1, s2);
    assert_eq!(s1.primitives, scene.len());
}
