//! `tests/atrament/gpu/tst_atrament_gpuframe.cpp`, ported: `GpuFrameBuilder`'s batches (one
//! instanced draw per batch, so the fewer the better — a primitive joins an earlier batch of its
//! kind and texture when nothing drawn after that batch overlaps its pixels; painter's order holds
//! wherever pixels overlap) and the path atlas's tiles per fill rule. No GPU needed: what the
//! batches are is the builder's; that the renderer draws them as the CPU renderer does is
//! goldens.rs's and frames.rs's.

mod support;

use atrament_base::{BLACK, FillRule, Rect, pt, rgb};
use atrament_gpu::frame::GpuQuadInstance;
use atrament_gpu::{GpuFrame, GpuFrameBuilder, GpuKind, GpuTexture};
use atrament_scene::{Atlas, AtlasKind, PathBuilder, PathPrimitive, Scene};
use support::{glyph_at, glyph_bitmap, quad};

fn kinds(frame: &GpuFrame) -> Vec<GpuKind> {
    frame.batches.iter().map(|b| b.kind).collect()
}

fn small_glyph(atlas: &mut Atlas) -> atrament_scene::AtlasTile {
    atlas
        .get_or_insert(1, AtlasKind::Alpha, || Some(glyph_bitmap(6, 8, 0.4)))
        .expect("a glyph")
}

/// A page's rows: each a highlight under its glyphs, the rows apart — every highlight in one
/// batch, every glyph in another (not two per row).
#[test]
fn rows_of_text_make_two_batches() {
    let mut atlas = Atlas::new(64);
    let glyph = small_glyph(&mut atlas);
    let mut scene = Scene::new();
    for row in 0..10 {
        let y = row as f32 * 20.0;
        scene.insert(quad(Rect::from_xywh(4.0, y, 40.0, 12.0), rgb(0xfae2b5)));
        for g in 0..4 {
            scene.insert(glyph_at(glyph, 6.0 + g as f32 * 8.0, y + 2.0, BLACK));
        }
    }
    let frame = GpuFrameBuilder::new().build(&scene, &atlas, 100, 200);
    assert_eq!(kinds(&frame), [GpuKind::Quad, GpuKind::Sprite]);
    assert_eq!(frame.batches[0].count, 10);
    assert_eq!(frame.batches[1].count, 40);
    assert_eq!(frame.primitives, 50);
}

/// A quad, a glyph over it, a quad over the glyph: three batches, in that order.
#[test]
fn overlapping_primitives_keep_their_order() {
    let mut atlas = Atlas::new(64);
    let glyph = small_glyph(&mut atlas);
    let mut scene = Scene::new();
    scene.insert(quad(Rect::from_xywh(0.0, 0.0, 20.0, 20.0), rgb(0xff0000)));
    scene.insert(glyph_at(glyph, 4.0, 4.0, BLACK));
    scene.insert(quad(Rect::from_xywh(5.0, 5.0, 4.0, 4.0), rgb(0x0000ff)));
    let frame = GpuFrameBuilder::new().build(&scene, &atlas, 40, 40);
    assert_eq!(
        kinds(&frame),
        [GpuKind::Quad, GpuKind::Sprite, GpuKind::Quad]
    );
}

/// A quad that touches nothing drawn since joins the first batch; one touching the glyph cannot.
#[test]
fn a_primitive_joins_past_what_it_does_not_touch() {
    let mut atlas = Atlas::new(64);
    let glyph = small_glyph(&mut atlas);
    let mut scene = Scene::new();
    scene.insert(quad(Rect::from_xywh(0.0, 0.0, 20.0, 20.0), rgb(0xff0000)));
    scene.insert(glyph_at(glyph, 4.0, 4.0, BLACK));
    scene.insert(quad(Rect::from_xywh(30.0, 0.0, 10.0, 10.0), rgb(0x00ff00))); // apart from the glyph
    scene.insert(quad(Rect::from_xywh(6.0, 6.0, 2.0, 2.0), rgb(0x0000ff))); // on the glyph
    let frame = GpuFrameBuilder::new().build(&scene, &atlas, 60, 40);
    assert_eq!(
        kinds(&frame),
        [GpuKind::Quad, GpuKind::Sprite, GpuKind::Quad]
    );
    assert_eq!(frame.batches[0].count, 2);
    assert_eq!(frame.batches[2].count, 1);
}

/// The same path filled non-zero and even-odd: two coverages, so two tiles of the path atlas;
/// each drawn again finds its own.
#[test]
fn a_paths_fill_rule_is_its_own_tile() {
    let mut b = PathBuilder::new();
    for inset in [0.0f32, 8.0] {
        b.move_to(pt(4.0 + inset, 4.0 + inset));
        b.line_to(pt(36.0 - inset, 4.0 + inset));
        b.line_to(pt(36.0 - inset, 36.0 - inset));
        b.line_to(pt(4.0 + inset, 36.0 - inset));
        b.close();
    }
    let non_zero = b.build(BLACK, support::everywhere());
    let even_odd = PathPrimitive {
        fill_rule: FillRule::EvenOdd,
        ..non_zero.clone()
    };
    let atlas = Atlas::new(64);
    let mut builder = GpuFrameBuilder::new();
    let mut draw = |p: &PathPrimitive| {
        let mut scene = Scene::new();
        scene.insert(p.clone());
        builder.build(&scene, &atlas, 40, 40);
        builder.path_atlas().tile_count()
    };
    assert_eq!(draw(&non_zero), 1);
    assert_eq!(draw(&even_odd), 2);
    draw(&non_zero);
    assert_eq!(draw(&even_odd), 2);
}

/// Glyphs of two atlas pages: a batch per page, however far apart.
#[test]
fn different_textures_stay_apart() {
    let mut atlas = Atlas::new(64); // (the smallest page) a glyph per page
    let a = atlas
        .get_or_insert(1, AtlasKind::Alpha, || Some(glyph_bitmap(40, 40, 0.4)))
        .expect("a");
    let b = atlas
        .get_or_insert(2, AtlasKind::Alpha, || Some(glyph_bitmap(40, 40, 0.4)))
        .expect("b");
    assert_ne!(a.page, b.page);
    let mut scene = Scene::new();
    scene.insert(glyph_at(a, 0.0, 0.0, BLACK));
    scene.insert(glyph_at(b, 50.0, 0.0, BLACK));
    scene.insert(glyph_at(a, 100.0, 0.0, BLACK));
    let frame = GpuFrameBuilder::new().build(&scene, &atlas, 150, 50);
    assert_eq!(kinds(&frame), [GpuKind::Sprite, GpuKind::Sprite]);
    assert_eq!(frame.batches[0].count, 2);
    assert_eq!(frame.batches[0].texture, GpuTexture::Atlas(a.page));
}

/// Each batch's instances are contiguous at its offset, in the order they were added.
#[test]
fn instances_follow_their_batches() {
    let mut atlas = Atlas::new(64);
    let glyph = small_glyph(&mut atlas);
    let mut scene = Scene::new();
    scene.insert(quad(Rect::from_xywh(0.0, 0.0, 10.0, 10.0), rgb(0xff0000)));
    scene.insert(glyph_at(glyph, 0.0, 20.0, BLACK));
    scene.insert(quad(Rect::from_xywh(20.0, 0.0, 10.0, 10.0), rgb(0x00ff00)));
    let frame = GpuFrameBuilder::new().build(&scene, &atlas, 40, 40);
    assert_eq!(frame.batches.len(), 2);
    let mut expected = 0usize;
    for b in &frame.batches {
        assert_eq!(b.offset, expected);
        expected += b.count as usize * b.kind.layout().stride as usize;
    }
    assert_eq!(frame.instances.len(), expected);
    let size = size_of::<GpuQuadInstance>();
    let second: GpuQuadInstance = bytemuck::pod_read_unaligned(&frame.instances[size..2 * size]);
    assert_eq!(second.rect[0], 20.0); // the second quad after the first in their batch
}
