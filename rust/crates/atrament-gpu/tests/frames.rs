//! `tests/atrament/gpu/tst_atrament_gpu.cpp`'s cases over several frames
//! (tests/atrament/gpu/framecases.h, and `offscreenTargetKeepsTheLastFrame`), ported: one renderer
//! and builder kept between frames, so atlas pages changed between them reach the GPU (dirty
//! rectangles, new pages, pages shared by two renderers), pictures and path tiles go up once, and
//! the frame's opacity fades every colour. Each frame is drawn offscreen, read back and checked
//! against the CPU renderer's, every pixel within 2 per channel unless the case says otherwise.
//! goldens.rs has the single-scene cases. Runs on whatever adapter wgpu finds (a GPU, or
//! lavapipe); none: each test says so and passes, where the C++ test skips.

mod support;

use atrament_base::{BLACK, Color, Corners, Edges, Rect, TRANSPARENT, WHITE, pt, rgb, rgba};
use atrament_gpu::{GpuContext, GpuFrameBuilder, GpuRenderer, Offscreen, RenderStats};
use atrament_raster::{RasterRenderer, RasterTarget};
use atrament_scene::{
    Atlas, AtlasBitmap, AtlasKind, AtlasTile, ImageData, MonochromeSprite, PathBuilder, Picture,
    Scene,
};
use support::{everywhere, glyph_bitmap, pattern, quad, quad_with, shadow};

fn context() -> Option<GpuContext> {
    let context = GpuContext::headless();
    if context.is_none() {
        eprintln!("no GPU adapter: the GPU frame tests are skipped");
    }
    context
}

/// How close the GPU's pixels must be to the CPU's: every channel within `tolerance`, but for
/// `allowed` pixels, which may be off by up to `limit` (gpucases.h).
#[derive(Clone, Copy)]
struct Tolerance {
    tolerance: i32,
    allowed: usize,
    limit: i32,
}

const DEFAULT: Tolerance = Tolerance {
    tolerance: 2,
    allowed: 0,
    limit: 2,
};

fn check(gpu: &[atrament_base::Pixel], cpu: &RasterTarget, t: Tolerance) {
    assert_eq!(gpu.len(), cpu.pixels.len());
    let (mut largest, mut over, mut first) = (0, 0usize, None);
    for (i, (a, b)) in gpu.iter().zip(&cpu.pixels).enumerate() {
        let d = [
            (a.r as i32 - b.r as i32).abs(),
            (a.g as i32 - b.g as i32).abs(),
            (a.b as i32 - b.b as i32).abs(),
            (a.a as i32 - b.a as i32).abs(),
        ]
        .into_iter()
        .max()
        .unwrap();
        largest = largest.max(d);
        if d > t.tolerance {
            over += 1;
            first.get_or_insert((i % cpu.width as usize, i / cpu.width as usize, *a, *b));
        }
    }
    assert!(
        over <= t.allowed && largest <= t.tolerance.max(t.limit),
        "{over} pixels differ by more than {} (largest {largest}), first (x, y, GPU, CPU) {first:?}",
        t.tolerance
    );
}

/// Frames through one renderer and builder (framecases.h's `DrawFrame`).
struct Persistent<'c> {
    context: &'c GpuContext,
    renderer: GpuRenderer,
    builder: GpuFrameBuilder,
}

impl<'c> Persistent<'c> {
    fn new(context: &'c GpuContext) -> Self {
        Persistent {
            context,
            renderer: GpuRenderer::new(context, wgpu::TextureFormat::Rgba8Unorm),
            builder: GpuFrameBuilder::new(),
        }
    }

    /// `scene` drawn into a new offscreen target as large as `cpu`, checked against it.
    fn draw(
        &mut self,
        scene: &Scene,
        atlas: &mut Atlas,
        cpu: &RasterTarget,
        clear: Color,
        tolerance: Tolerance,
        opacity: f32,
    ) -> RenderStats {
        let frame = self.builder.build(scene, atlas, cpu.width, cpu.height);
        let target = Offscreen::new(self.context, cpu.width, cpu.height);
        self.renderer.render(
            &frame,
            atlas,
            self.builder.path_atlas_mut(),
            target.view(),
            clear,
            opacity,
        );
        check(&target.read(self.context), cpu, tolerance);
        self.renderer.stats()
    }
}

fn cpu_frame(scene: &Scene, atlas: &Atlas, w: i32, h: i32, clear: Color) -> RasterTarget {
    let mut cpu = RasterTarget::new(w, h);
    RasterRenderer::new().render_target(scene, atlas, &mut cpu, clear, None);
    cpu
}

fn sprite(tile: AtlasTile, x: f32, y: f32, color: Color) -> MonochromeSprite {
    support::glyph_at(tile, x, y, color)
}

/// One renderer over three frames of one atlas: glyphs added to a page already on the GPU (its
/// dirty rectangle), a new page, a page whose tiles were dropped and filled with others — each
/// frame as the CPU draws it.
#[test]
fn atlas_changes_reach_the_gpu() {
    let Some(context) = context() else { return };
    let mut gpu = Persistent::new(&context);
    let mut atlas = Atlas::new(64); // small pages: new ones come quickly
    let mut next = 1u64;
    let mut tiles: Vec<AtlasTile> = Vec::new();
    for frame in 0..3 {
        atlas.begin_frame();
        for _ in 0..12 + frame * 20 {
            let key = next;
            next += 1;
            let tile = atlas.get_or_insert(key, AtlasKind::Alpha, || {
                Some(glyph_bitmap(
                    6 + (key % 5) as i32,
                    9 + (key % 3) as i32,
                    0.3 + (key % 4) as f32 / 8.0,
                ))
            });
            tiles.push(tile.expect("a glyph's tile"));
        }
        if frame == 2 {
            atlas.collect_garbage(0); // the first frames' tiles go; their space is used again
            tiles.drain(..12);
        }
        let mut scene = Scene::new();
        scene.insert(quad(Rect::from_xywh(0.0, 0.0, 200.0, 100.0), rgb(0xffffff)));
        for (i, &tile) in tiles.iter().enumerate().take(200) {
            scene.insert(sprite(
                tile,
                2.0 + (i % 20) as f32 * 9.75,
                2.0 + (i / 20) as f32 * 12.0,
                rgb(0x202020),
            ));
        }
        let cpu = cpu_frame(&scene, &atlas, 200, 100, WHITE);
        let stats = gpu.draw(&scene, &mut atlas, &cpu, WHITE, DEFAULT, 1.0);
        assert!(stats.batches > 0, "frame {frame}");
        if frame > 0 {
            assert!(
                stats.uploaded_bytes > 0,
                "frame {frame}: the new glyphs were not uploaded"
            );
        }
    }
}

/// A glyph one texel wide added to a page already on the GPU: its dirty rectangle, one column.
#[test]
fn one_texel_wide_change() {
    let Some(context) = context() else { return };
    let mut gpu = Persistent::new(&context);
    let mut atlas = Atlas::new(64);
    let first = atlas
        .get_or_insert(1, AtlasKind::Alpha, || Some(glyph_bitmap(8, 10, 0.5)))
        .expect("a glyph");
    let mut scene = Scene::new();
    scene.insert(quad(Rect::from_xywh(0.0, 0.0, 40.0, 20.0), WHITE));
    scene.insert(MonochromeSprite {
        bounds: Rect::from_xywh(2.0, 2.0, 8.0, 10.0),
        ..sprite(first, 0.0, 0.0, BLACK)
    });
    let cpu = cpu_frame(&scene, &atlas, 40, 20, WHITE);
    gpu.draw(&scene, &mut atlas, &cpu, WHITE, DEFAULT, 1.0);
    let bar = AtlasBitmap {
        width: 1,
        height: 9,
        bytes_per_pixel: 1,
        pixels: vec![255; 9],
    };
    let thin = atlas
        .get_or_insert(2, AtlasKind::Alpha, || Some(bar))
        .expect("a one-texel bar");
    scene.insert(MonochromeSprite {
        bounds: Rect::from_xywh(20.0, 2.0, 1.0, 9.0),
        ..sprite(thin, 0.0, 0.0, BLACK)
    });
    let cpu = cpu_frame(&scene, &atlas, 40, 20, WHITE);
    let dirty = atlas.pages()[thin.page as usize].dirty; // (the tile with the atlas's margin)
    assert!(dirty.size.width <= 3.0, "{dirty:?}");
    let stats = gpu.draw(&scene, &mut atlas, &cpu, WHITE, DEFAULT, 1.0);
    // The dirty rectangle went up, not the page.
    assert_eq!(
        stats.uploaded_bytes,
        (dirty.size.width * dirty.size.height) as usize
    );
}

/// A picture goes up once: its bytes the first frame, none while it stays.
#[test]
fn pictures_uploaded_once() {
    let Some(context) = context() else { return };
    let mut gpu = Persistent::new(&context);
    let mut atlas = Atlas::default();
    let mut scene = Scene::new();
    scene.insert(Picture {
        bounds: Rect::from_xywh(4.0, 4.0, 28.0, 20.0),
        mask: everywhere(),
        image: Some(ImageData::new(7, 5, pattern(7, 5))),
        ..Picture::default()
    });
    let cpu = cpu_frame(&scene, &atlas, 40, 30, TRANSPARENT);
    let stats = gpu.draw(&scene, &mut atlas, &cpu, TRANSPARENT, DEFAULT, 1.0);
    assert_eq!(stats.uploaded_bytes, 7 * 5 * 4);
    assert_eq!(stats.textures, 1);
    let stats = gpu.draw(&scene, &mut atlas, &cpu, TRANSPARENT, DEFAULT, 1.0);
    assert_eq!(stats.uploaded_bytes, 0);
}

/// Every colour × the frame's opacity (a fading window).
#[test]
fn opacity() {
    let Some(context) = context() else { return };
    let mut gpu = Persistent::new(&context);
    let mut atlas = Atlas::default();
    let mut scene = Scene::new();
    scene.insert(quad_with(
        Rect::from_xywh(10.0, 10.0, 80.0, 40.0),
        rgb(0x3366cc),
        Corners::all(6.0),
        Edges::all(2.0),
        rgb(0xffffff),
    ));
    scene.insert(shadow(
        Rect::from_xywh(100.0, 10.0, 50.0, 40.0),
        Color::new(0.0, 0.0, 0.0, 0.6),
        6.0,
    ));
    let mut cpu = cpu_frame(&scene, &atlas, 160, 60, TRANSPARENT);
    // The CPU's frame faded by half: what the GPU's opacity must give, within a level more.
    let half = |v: u8| ((v as i32 + 1) / 2) as u8;
    for p in &mut cpu.pixels {
        *p = atrament_base::Pixel::new(half(p.r), half(p.g), half(p.b), half(p.a));
    }
    let tolerance = Tolerance {
        tolerance: 3,
        allowed: 0,
        limit: 3,
    };
    gpu.draw(&scene, &mut atlas, &cpu, TRANSPARENT, tolerance, 0.5);
}

/// Two windows' renderers on one atlas: each marks the pages it copied clean; the other then
/// takes the whole page instead of a dirty rectangle that misses what was cleaned.
#[test]
fn atlas_shared_by_two_renderers() {
    let Some(context) = context() else { return };
    let mut a = Persistent::new(&context);
    let mut b = Persistent::new(&context);
    let mut atlas = Atlas::new(64);
    let mut tiles: Vec<AtlasTile> = Vec::new();
    let mut key = 1u64;
    let mut add = |atlas: &mut Atlas, tiles: &mut Vec<AtlasTile>, n: usize| {
        for _ in 0..n {
            let k = key;
            let tile = atlas.get_or_insert(k, AtlasKind::Alpha, || {
                Some(glyph_bitmap(
                    6 + (k % 4) as i32,
                    9,
                    0.25 + (k % 3) as f32 / 4.0,
                ))
            });
            key += 1;
            tiles.push(tile.expect("a glyph's tile"));
        }
    };
    let draw = |renderer: &mut Persistent, atlas: &mut Atlas, tiles: &[AtlasTile]| {
        let mut scene = Scene::new();
        for (i, &tile) in tiles.iter().enumerate() {
            scene.insert(sprite(
                tile,
                2.0 + (i % 12) as f32 * 10.0,
                2.0 + (i / 12) as f32 * 12.0,
                BLACK,
            ));
        }
        let cpu = cpu_frame(&scene, atlas, 124, 40, WHITE);
        renderer.draw(&scene, atlas, &cpu, WHITE, DEFAULT, 1.0)
    };
    add(&mut atlas, &mut tiles, 6);
    draw(&mut a, &mut atlas, &tiles);
    add(&mut atlas, &mut tiles, 4);
    draw(&mut a, &mut atlas, &tiles); // a cleans the page
    draw(&mut b, &mut atlas, &tiles); // b's first copy: whole
    add(&mut atlas, &mut tiles, 3);
    draw(&mut b, &mut atlas, &tiles); // b cleans: only b's copy is up to date from the dirty rectangle
    let stats = draw(&mut a, &mut atlas, &tiles); // a must take the whole page
    assert_eq!(stats.uploaded_bytes, 64 * 64);
}

/// A path drawn again at the same place within its pixel keeps its tile in the builder's path
/// atlas: the second frame uploads nothing.
#[test]
fn path_tiles_cached() {
    let Some(context) = context() else { return };
    let mut gpu = Persistent::new(&context);
    let mut atlas = Atlas::default();
    let blob = |x: f32, y: f32| {
        let mut b = PathBuilder::new();
        b.move_to(pt(x, y));
        b.cubic_to(
            pt(x + 30.0, y - 10.0),
            pt(x + 40.0, y + 30.0),
            pt(x + 10.0, y + 25.0),
        );
        b.close();
        b.build(rgba(0x3050c0c0), everywhere())
    };
    let mut scene = Scene::new();
    for (x, y) in [(5.25, 15.0), (55.25, 15.0), (105.5, 15.0)] {
        scene.insert(blob(x, y));
    }
    let cpu = cpu_frame(&scene, &atlas, 160, 60, WHITE);
    let stats = gpu.draw(&scene, &mut atlas, &cpu, WHITE, DEFAULT, 1.0);
    assert!(stats.uploaded_bytes > 0);
    let stats = gpu.draw(&scene, &mut atlas, &cpu, WHITE, DEFAULT, 1.0);
    assert_eq!(stats.uploaded_bytes, 0);
}

/// One offscreen target drawn into twice (a benchmark's frames without a window): it holds the
/// second frame, as the CPU draws it, once the GPU finished.
#[test]
fn offscreen_target_keeps_the_last_frame() {
    let Some(context) = context() else { return };
    let mut atlas = Atlas::default();
    let mut renderer = GpuRenderer::new(&context, wgpu::TextureFormat::Rgba8Unorm);
    let mut builder = GpuFrameBuilder::new();
    let target = Offscreen::new(&context, 120, 60);
    let mut first = Scene::new();
    first.insert(quad(Rect::from_xywh(0.0, 0.0, 120.0, 60.0), rgb(0xcc3333)));
    let mut second = Scene::new();
    second.insert(quad_with(
        Rect::from_xywh(10.0, 10.0, 60.0, 30.0),
        rgb(0x3366cc),
        Corners::all(6.0),
        Edges::default(),
        Color::default(),
    ));
    for scene in [&first, &second] {
        let frame = builder.build(scene, &atlas, 120, 60);
        renderer.render(
            &frame,
            &mut atlas,
            builder.path_atlas_mut(),
            target.view(),
            WHITE,
            1.0,
        );
    }
    let gpu = target.read(&context);
    let cpu = cpu_frame(&second, &atlas, 120, 60, WHITE);
    check(&gpu, &cpu, DEFAULT);
}
