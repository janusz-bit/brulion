//! `tests/atrament/scene/tst_atrament_scene.cpp`, ported: the atlas (packing, keys, eviction),
//! paths, a scene's bounds and the damage between two frames' scenes.

use std::collections::HashSet;

use atrament_base::*;
use atrament_scene::*;

fn alpha_bitmap(w: i32, h: i32, value: u8) -> AtlasBitmap {
    AtlasBitmap {
        width: w,
        height: h,
        bytes_per_pixel: 1,
        pixels: vec![value; (w * h) as usize],
    }
}

fn overlap(a: &AtlasTile, b: &AtlasTile) -> bool {
    a.page == b.page
        && a.x < b.x + b.width
        && b.x < a.x + a.width
        && a.y < b.y + b.height
        && b.y < a.y + a.height
}

#[test]
fn atlas_inserts_once() {
    let mut atlas = Atlas::new(256);
    let mut made = 0;
    let a = atlas.get_or_insert(42, AtlasKind::Alpha, || {
        made += 1;
        Some(alpha_bitmap(10, 12, 200))
    });
    let b = atlas.get_or_insert(42, AtlasKind::Alpha, || {
        made += 1;
        Some(alpha_bitmap(10, 12, 200))
    });
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(made, 1);
    assert_eq!(a.x, b.x);
    assert_eq!((a.width, a.height), (10, 12));
    assert_eq!(atlas.tile_count(), 1);
    assert!(atlas.find(42).is_some());
    assert!(atlas.find(43).is_none());
}

#[test]
fn atlas_tiles_never_overlap() {
    let mut atlas = Atlas::new(256);
    let mut tiles: Vec<AtlasTile> = Vec::new();
    for i in 0..300 {
        let w = 3 + (i * 7) % 29;
        let h = 4 + (i * 13) % 23;
        let t = atlas
            .get_or_insert(i as u64, AtlasKind::Alpha, || Some(alpha_bitmap(w, h, 1)))
            .unwrap();
        assert!(t.x >= 1 && t.y >= 1);
        assert!(t.x + t.width <= atlas.pages()[t.page as usize].width);
        assert!(t.y + t.height <= atlas.pages()[t.page as usize].height);
        assert!(tiles.iter().all(|o| !overlap(&t, o)));
        tiles.push(t);
    }
}

#[test]
fn atlas_blits_pixels() {
    let mut atlas = Atlas::new(128);
    let mut b = alpha_bitmap(3, 2, 0);
    for (i, p) in b.pixels[..6].iter_mut().enumerate() {
        *p = (10 * (i + 1)) as u8;
    }
    let t = atlas
        .get_or_insert(1, AtlasKind::Alpha, || Some(b))
        .unwrap();
    let page = &atlas.pages()[t.page as usize];
    assert_eq!(page.alpha(t.x, t.y), 10);
    assert_eq!(page.alpha(t.x + 2, t.y), 30);
    assert_eq!(page.alpha(t.x, t.y + 1), 40);
    assert_eq!(page.alpha(t.x + 2, t.y + 1), 60);
    // The padding around a tile stays empty.
    assert_eq!(page.alpha(t.x + 3, t.y), 0);
    assert!(!page.dirty.is_empty());
    assert!(page.revision > 0);
    assert_eq!(page.clean_revision, 0);
    atlas.mark_clean(t.page);
    let page = &atlas.pages()[t.page as usize];
    assert!(page.dirty.is_empty());
    // What a GPU mirror compares its copy with: dirty holds the changes after this revision.
    assert_eq!(page.clean_revision, page.revision);

    let c = AtlasBitmap {
        width: 1,
        height: 1,
        bytes_per_pixel: 4,
        pixels: vec![1, 2, 3, 4],
    };
    let ct = atlas
        .get_or_insert(2, AtlasKind::Color, || Some(c))
        .unwrap();
    assert_ne!(ct.page, t.page);
    assert_eq!(
        atlas.pages()[ct.page as usize].color(ct.x, ct.y),
        Pixel::new(1, 2, 3, 4)
    );
}

#[test]
fn atlas_empty_bitmap() {
    let mut atlas = Atlas::new(64);
    let mut made = 0;
    let t = atlas.get_or_insert(7, AtlasKind::Alpha, || {
        made += 1;
        Some(AtlasBitmap::default())
    });
    assert!(t.unwrap().is_empty());
    atlas.get_or_insert(7, AtlasKind::Alpha, || {
        made += 1;
        Some(AtlasBitmap::default())
    });
    assert_eq!(made, 1);
    assert!(atlas.pages().is_empty());
}

#[test]
fn atlas_new_page_when_full() {
    let mut atlas = Atlas::new(64);
    let mut pages = HashSet::new();
    for i in 0..40 {
        let t = atlas
            .get_or_insert(i, AtlasKind::Alpha, || Some(alpha_bitmap(20, 20, 9)))
            .unwrap();
        pages.insert(t.page);
    }
    // 4 tiles of 22×22 fit a 64×64 page.
    assert_eq!(pages.len(), 10);
}

#[test]
fn atlas_huge_tile_own_page() {
    let mut atlas = Atlas::new(64);
    let t = atlas
        .get_or_insert(1, AtlasKind::Alpha, || Some(alpha_bitmap(100, 30, 5)))
        .unwrap();
    assert_eq!(atlas.pages()[t.page as usize].width, 102);
    assert_eq!(atlas.pages()[t.page as usize].alpha(t.x + 99, t.y + 29), 5);
}

#[test]
fn atlas_garbage_collection() {
    let mut atlas = Atlas::new(64);
    atlas.begin_frame();
    atlas.get_or_insert(1, AtlasKind::Alpha, || Some(alpha_bitmap(20, 20, 1)));
    atlas.get_or_insert(2, AtlasKind::Alpha, || Some(alpha_bitmap(20, 20, 1)));
    for _ in 0..5 {
        atlas.begin_frame();
        assert!(atlas.find(1).is_some()); // 1 stays in use, 2 does not
        atlas.collect_garbage(3);
    }
    assert!(atlas.find(1).is_some());
    assert!(atlas.find(2).is_none());
    // Once nothing uses the page, it is cleared and packed from the top again.
    for _ in 0..5 {
        atlas.begin_frame();
        atlas.collect_garbage(3);
    }
    assert_eq!(atlas.tile_count(), 0);
    let t = atlas
        .get_or_insert(3, AtlasKind::Alpha, || Some(alpha_bitmap(20, 20, 1)))
        .unwrap();
    assert_eq!((t.x, t.y), (1, 1));
}

#[test]
fn atlas_rejects_wrong_format() {
    let mut atlas = Atlas::new(64);
    // 1 byte per pixel into a colour page.
    let t = atlas.get_or_insert(1, AtlasKind::Color, || Some(alpha_bitmap(4, 4, 1)));
    assert!(t.is_none());
    assert!(atlas.find(1).is_none());
}

#[test]
fn path_bounds() {
    let mut b = PathBuilder::new();
    b.move_to(pt(10., 10.));
    b.line_to(pt(30., 10.));
    b.quad_to(pt(40., 20.), pt(30., 30.));
    b.close();
    b.arc_to(pt(0., 0.), 5., 0., std::f32::consts::PI);
    let p = b.build(BLACK, ContentMask::new(Rect::from_xywh(0., 0., 100., 100.)));
    assert_eq!(p.contour_ends.len(), 2);
    assert!(p.bounds.left() <= -5. + 0.01);
    assert!(p.bounds.right() > 34. && p.bounds.right() <= 35.01);
    assert_eq!(p.bounds.bottom(), 30.0);
}

#[test]
fn scene_bounds_under_mask() {
    let mut scene = Scene::new();
    scene.insert(Quad {
        bounds: Rect::from_xywh(0., 0., 100., 100.),
        mask: ContentMask::new(Rect::from_xywh(10., 10., 20., 20.)),
        background: Background::solid(WHITE),
        ..Default::default()
    });
    scene.insert(Shadow {
        bounds: Rect::from_xywh(200., 200., 10., 10.),
        mask: ContentMask::new(Rect::from_xywh(0., 0., 1000., 1000.)),
        blur_radius: 4.,
        ..Default::default()
    });
    let b = scene.bounds();
    assert_eq!(b.left(), 10.0);
    assert!(b.right() > 210. + 6.);
}

// --- Damage: the pixels two frames' scenes differ in ------------------------------------------

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_xywh(x, y, w, h)
}

fn quad_in(bounds: Rect, colour: Color, mask: Rect) -> Quad {
    Quad {
        bounds,
        mask: ContentMask::new(mask),
        background: Background::solid(colour),
        ..Default::default()
    }
}

fn quad(bounds: Rect, colour: Color) -> Quad {
    quad_in(bounds, colour, r(0., 0., 1000., 1000.))
}

fn scene_of(primitives: impl IntoIterator<Item = Primitive>) -> Scene {
    let mut s = Scene::new();
    for p in primitives {
        s.insert(p);
    }
    s
}

fn quads(qs: &[Quad]) -> Scene {
    scene_of(qs.iter().map(|q| Primitive::Quad(*q)))
}

#[test]
fn damage_of_the_same_scene_is_none() {
    let a = quads(&[
        quad(r(0., 0., 10., 10.), rgb(0xff0000)),
        quad(r(20., 0., 10., 10.), rgb(0x00ff00)),
    ]);
    let b = quads(&[
        quad(r(0., 0., 10., 10.), rgb(0xff0000)),
        quad(r(20., 0., 10., 10.), rgb(0x00ff00)),
    ]);
    assert!(scene_damage(&a, &b).is_empty());
    assert!(scene_damage(&Scene::new(), &Scene::new()).is_empty());
    // A scene cleared for the next frame has no damage until the Window gives it its own.
    let mut c = a.clone();
    c.set_damage(Some(r(0., 0., 5., 5.)));
    c.clear();
    assert!(c.damage().is_none() && c.is_empty());
}

/// A primitive changed (its colour): its bounds, nothing else.
#[test]
fn damage_of_a_changed_primitive() {
    let a = quads(&[
        quad(r(0., 0., 10., 10.), rgb(0xff0000)),
        quad(r(20., 5., 10., 10.), rgb(0x00ff00)),
    ]);
    let b = quads(&[
        quad(r(0., 0., 10., 10.), rgb(0xff0000)),
        quad(r(20., 5., 10., 10.), rgb(0x0000ff)),
    ]);
    assert_eq!(scene_damage(&a, &b), r(20., 5., 10., 10.));
    // Moved: where it was and where it is.
    let c = quads(&[
        quad(r(0., 0., 10., 10.), rgb(0xff0000)),
        quad(r(40., 5., 10., 10.), rgb(0x00ff00)),
    ]);
    assert_eq!(scene_damage(&a, &c), r(20., 5., 30., 10.));
}

/// The same primitives in another order: nothing (the batches' order is the renderer's).
#[test]
fn damage_whatever_the_order() {
    let red = quad(r(0., 0., 10., 10.), rgb(0xff0000));
    let green = quad(r(20., 0., 10., 10.), rgb(0x00ff00));
    assert!(scene_damage(&quads(&[red, green, red]), &quads(&[red, red, green])).is_empty());
    // A second copy is one more, not the same one.
    assert_eq!(
        scene_damage(&quads(&[red]), &quads(&[red, red])),
        red.bounds
    );
}

/// A new primitive and a gone one: their visible parts (cut by their masks), the union.
#[test]
fn damage_of_new_and_gone_primitives_cut_by_their_masks() {
    let kept = quad(r(0., 0., 10., 10.), rgb(0xff0000));
    let gone = quad_in(
        r(100., 100., 50., 50.),
        rgb(0x00ff00),
        r(100., 100., 20., 20.),
    );
    let added = quad(r(200., 0., 10., 10.), rgb(0x0000ff));
    assert_eq!(
        scene_damage(&quads(&[kept, gone]), &quads(&[kept, added])),
        r(100., 0., 110., 120.)
    );
    assert_eq!(
        scene_damage(&quads(&[kept]), &quads(&[kept, added])),
        added.bounds
    );
    assert_eq!(
        scene_damage(&quads(&[kept, gone]), &quads(&[kept])),
        r(100., 100., 20., 20.)
    );
    assert_eq!(
        scene_damage(&quads(&[gone, kept]), &quads(&[kept])),
        r(100., 100., 20., 20.)
    );
}

/// A frame like the one before but for a row in the middle (a keystroke): only the changed, added
/// and gone ones count, and the ones between that only swapped places do not.
#[test]
fn damage_of_a_change_amid_many_kept_in_order() {
    let rows: Vec<Quad> = (0..200)
        .map(|i| {
            quad(
                r(0., i as f32 * 4., 100., 3.),
                rgb(0x101010 * (i % 8) as u32),
            )
        })
        .collect();
    let before = quads(&rows);
    let mut typed = rows.clone();
    typed[100].background = Background::solid(rgb(0xff0000)); // changed
    typed.insert(101, quad(r(0., 401., 50., 3.), rgb(0))); // added
    typed.swap(98, 99); // the same, swapped
    typed.remove(150); // gone (row 149)
    assert_eq!(
        scene_damage(&before, &quads(&typed)),
        r(0., 400., 100., 199.)
    );
    assert_eq!(
        scene_damage(&quads(&typed), &before),
        r(0., 400., 100., 199.)
    );
    // Fewer at the end, more at the start: the scenes' ends never overlap.
    assert_eq!(
        scene_damage(&before, &quads(&rows[..10])),
        r(0., 40., 100., 759.)
    );
    let mut doubled = vec![rows[0]];
    doubled.extend_from_slice(&rows);
    assert_eq!(scene_damage(&before, &quads(&doubled)), rows[0].bounds);
    // −0 and +0 are equal, so they hash alike: amid other primitives, out of order.
    let positive = quad(r(0., 0., 10., 10.), rgb(0xff0000));
    let mut negative = positive;
    negative.bounds.origin = pt(-0.0, -0.0);
    let other = quad(r(20., 0., 10., 10.), rgb(0x00ff00));
    assert!(
        scene_damage(
            &quads(&[other, positive, other]),
            &quads(&[other, other, negative])
        )
        .is_empty()
    );
}

/// Every kind compared by all its values: one value changed is a change.
#[test]
fn damage_of_every_kind() {
    let all = ContentMask::new(r(0., 0., 1000., 1000.));
    let shadow = Shadow {
        bounds: r(10., 10., 20., 20.),
        mask: all,
        color: rgb(0),
        blur_radius: 4.,
        ..Default::default()
    };
    let glyph = MonochromeSprite {
        bounds: r(40., 0., 8., 12.),
        mask: all,
        color: rgb(0x101010),
        tile: AtlasTile {
            page: 0,
            kind: AtlasKind::Alpha,
            x: 1,
            y: 2,
            width: 8,
            height: 12,
        },
    };
    let emoji = ColorSprite {
        bounds: r(60., 0., 16., 16.),
        mask: all,
        tile: AtlasTile {
            page: 0,
            kind: AtlasKind::Color,
            x: 3,
            y: 4,
            width: 16,
            height: 16,
        },
        ..Default::default()
    };
    let picture = Picture {
        bounds: r(80., 0., 16., 16.),
        mask: all,
        image: Some(ImageData::new(1, 1, vec![Pixel::new(1, 2, 3, 255)])),
        ..Default::default()
    };
    let path = PathPrimitive {
        mask: all,
        color: rgb(0x202020),
        bounds: r(100., 0., 10., 10.),
        points: vec![pt(100., 0.), pt(110., 0.), pt(105., 10.)],
        contour_ends: vec![3],
        fill_rule: FillRule::NonZero,
    };
    let underline = Underline {
        bounds: r(120., 10., 30., 2.),
        mask: all,
        color: rgb(0x303030),
        ..Default::default()
    };
    let with = |i: usize, p: Primitive| {
        let mut v: Vec<Primitive> = vec![
            shadow.into(),
            glyph.into(),
            emoji.into(),
            picture.clone().into(),
            path.clone().into(),
            underline.into(),
        ];
        v[i] = p;
        scene_of(v)
    };
    let before = with(0, shadow.into());
    assert!(scene_damage(&before, &with(0, shadow.into())).is_empty());
    let mut blurred = shadow;
    blurred.blur_radius = 6.;
    assert!(!scene_damage(&before, &with(0, blurred.into())).is_empty());
    let mut other = glyph;
    other.tile.x = 9; // (another glyph's tile, the same place)
    assert_eq!(scene_damage(&before, &with(1, other.into())), glyph.bounds);
    let mut faded = emoji;
    faded.opacity = 0.5;
    assert_eq!(scene_damage(&before, &with(2, faded.into())), emoji.bounds);
    let mut another = picture.clone();
    another.image = Some(ImageData::new(1, 1, vec![Pixel::new(1, 2, 3, 255)])); // (the same pixels)
    assert_eq!(
        scene_damage(&before, &with(3, another.into())),
        picture.bounds
    );
    let mut moved = path.clone();
    moved.points[2] = pt(106., 10.);
    assert_eq!(scene_damage(&before, &with(4, moved.into())), path.bounds);
    let mut even_odd = path.clone();
    even_odd.fill_rule = FillRule::EvenOdd;
    assert_eq!(
        scene_damage(&before, &with(4, even_odd.into())),
        path.bounds
    );
    let mut wavy = underline;
    wavy.wavy = true;
    assert_eq!(
        scene_damage(&before, &with(5, wavy.into())),
        underline.bounds
    );
}
