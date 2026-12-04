//! tst_atrament_layout's memo tests, ported: a root's layout kept across frames when its subtree
//! (every style field, the shape, the leaves' keys) and its space are the same — and laid out
//! again when any of them differs.

mod support;

use atrament_base::size;
use atrament_layout::*;
use support::*;

/// Every browser scene again in a next frame, rebuilt: its layout comes from the memo — checked
/// against laying it out again (the checking mode panics on any difference) — and is Chromium's.
#[test]
fn memo_keeps_the_browser_scenes() {
    for s in browser_scenes() {
        let mut e = LayoutEngine::new();
        for frame in 0..2 {
            e.clear();
            e.set_memo_check(frame == 1);
            let mut parser = SceneParser::new(&mut e, &s.scene);
            parser.key_leaves = true;
            let root = parser.parse();
            assert!(parser.error.is_empty(), "{}", parser.error);
            let order = parser.preorder.clone();
            e.compute(root, size(s.width, s.height));
            assert_eq!(e.memo_stats().hits, frame, "{}", s.name);
            assert_eq!(e.memo_stats().misses, 1, "{}", s.name);
            for (i, &n) in order.iter().enumerate() {
                let r = e.layout(n).rect;
                let got = [r.left(), r.top(), r.width(), r.height()];
                let want = &s.rects[i * 4..i * 4 + 4];
                assert!(
                    got.iter().zip(want).all(|(a, b)| (a - b).abs() <= 0.02),
                    "{}: frame {frame}, node {i}: {got:?} vs {want:?}",
                    s.name
                );
            }
        }
        // Without the checking mode, the kept layout is used as it is: no measure runs.
        e.clear();
        e.set_memo_check(false);
        let mut parser = SceneParser::new(&mut e, &s.scene);
        parser.key_leaves = true;
        let root = parser.parse();
        e.compute(root, size(s.width, s.height));
        assert_eq!(e.memo_stats().hits, 2, "{}", s.name);
        assert_eq!(e.measure_calls(), 0, "{}", s.name);
    }
}

/// A row of a text, an icon and a box with children: the node under test is the middle box.
struct MemoTree {
    root: NodeId,
    bx: NodeId,
    text: NodeId,
}

fn memo_tree(e: &mut LayoutEngine, box_style: &LayoutStyle, text_key: u64) -> MemoTree {
    let text = e.new_leaf_keyed(
        &S::new().grow(1.).0,
        words_of(vec![40., 30., 50., 20.]),
        text_key,
    );
    let icon = e.new_leaf(&S::new().size(16., 16.).0, None);
    let a = e.new_leaf(&S::new().size(30., 12.).0, None);
    let b = e.new_leaf(&S::new().size(50., 20.).grow(1.).0, None);
    let bx = e.new_node(box_style, &[a, b]);
    let root = e.new_node(&S::new().row().w(240.).pad(4.).0, &[text, icon, bx]);
    MemoTree { root, bx, text }
}

/// The box's style differs in one field from the last frame's: the memo misses (its fingerprint
/// holds every field) and the layout is what a fresh engine gives.
#[test]
fn memo_misses_every_style_field() {
    let mut base = S::new().row().w(100.).0;
    base.flex_basis = px(60.);
    base.margin.left = px(1.);
    type Change = Box<dyn Fn(&mut LayoutStyle)>;
    let changes: Vec<(&str, Change)> = vec![
        ("display", Box::new(|s| s.display = Display::None)),
        (
            "position",
            Box::new(|s| s.position = PositionType::Absolute),
        ),
        (
            "flexDirection",
            Box::new(|s| s.flex_direction = FlexDirection::Column),
        ),
        ("flexWrap", Box::new(|s| s.flex_wrap = FlexWrap::Wrap)),
        (
            "justifyContent",
            Box::new(|s| s.justify_content = JustifyContent::Center),
        ),
        (
            "alignItems",
            Box::new(|s| s.align_items = AlignItems::Center),
        ),
        (
            "alignSelf",
            Box::new(|s| s.align_self = AlignItems::FlexEnd),
        ),
        (
            "alignContent",
            Box::new(|s| s.align_content = AlignContent::Center),
        ),
        ("flexGrow", Box::new(|s| s.flex_grow = 1.)),
        ("flexShrink", Box::new(|s| s.flex_shrink = 0.)),
        ("flexBasis", Box::new(|s| s.flex_basis = px(70.))),
        ("width", Box::new(|s| s.width = px(110.))),
        ("height", Box::new(|s| s.height = px(30.))),
        ("minWidth", Box::new(|s| s.min_width = px(120.))),
        ("minHeight", Box::new(|s| s.min_height = px(40.))),
        ("maxWidth", Box::new(|s| s.max_width = px(90.))),
        ("maxHeight", Box::new(|s| s.max_height = px(10.))),
        ("aspectRatio", Box::new(|s| s.aspect_ratio = Some(2.))),
        ("margin", Box::new(|s| s.margin.top = px(3.))),
        ("padding", Box::new(|s| s.padding.left = 5.)),
        ("border", Box::new(|s| s.border.bottom = 2.)),
        ("rowGap", Box::new(|s| s.row_gap = 4.)),
        ("columnGap", Box::new(|s| s.column_gap = 6.)),
        ("inset", Box::new(|s| s.inset.left = px(8.))),
        ("overflowX", Box::new(|s| s.overflow_x = Overflow::Hidden)),
        ("overflowY", Box::new(|s| s.overflow_y = Overflow::Scroll)),
        (
            "-0 for +0",
            Box::new(|s| {
                s.margin.left = px(1.);
                s.padding.top = -0.0;
            }),
        ),
    ];
    for (name, change) in changes {
        let mut changed = base.clone();
        change(&mut changed);
        let space = (AvailableSpace::Definite(300.), AvailableSpace::MaxContent);
        let mut e = LayoutEngine::new();
        let first = memo_tree(&mut e, &base, 7);
        e.compute_in(first.root, space.0, space.1);
        e.clear();
        let t = memo_tree(&mut e, &changed, 7);
        e.compute_in(t.root, space.0, space.1);
        let equal = name == "-0 for +0";
        assert_eq!(e.memo_stats().hits, usize::from(equal), "{name}");
        assert_eq!(e.memo_stats().misses, if equal { 1 } else { 2 }, "{name}");
        let mut fresh = LayoutEngine::new();
        fresh.set_memo_enabled(false);
        let f = memo_tree(&mut fresh, &changed, 7);
        fresh.compute_in(f.root, space.0, space.1);
        for (a, b) in [(t.root, f.root), (t.bx, f.bx), (t.text, f.text)] {
            assert_eq!(e.layout(a).rect, fresh.layout(b).rect, "{name}");
        }
    }
}

/// The same styles but another available space (its kind or its size), another measure key, the
/// children in another order or one more: each is laid out again.
#[test]
fn memo_misses_another_space_tree_or_key() {
    let bx = S::new().row().w(100.).0;
    let mut e = LayoutEngine::new();
    let frame = |e: &mut LayoutEngine, w: AvailableSpace, h: AvailableSpace, key: u64| {
        e.clear();
        let t = memo_tree(e, &bx, key);
        e.compute_in(t.root, w, h);
    };
    use AvailableSpace::*;
    frame(&mut e, Definite(300.), MaxContent, 7);
    frame(&mut e, Definite(300.), MaxContent, 7);
    assert_eq!(e.memo_stats().hits, 1);
    frame(&mut e, Definite(301.), MaxContent, 7);
    frame(&mut e, Definite(300.), Definite(0.), 7);
    frame(&mut e, Definite(300.), MinContent, 7);
    frame(&mut e, MaxContent, MaxContent, 7);
    frame(&mut e, Definite(300.), MaxContent, 8);
    assert_eq!(e.memo_stats().hits, 1);
    assert_eq!(e.memo_stats().misses, 6);
    // The children in another order, then one more. (Without measured leaves: kept too.)
    let leaf = |e: &mut LayoutEngine, w: f32| e.new_leaf(&S::new().size(w, 10.).0, None);
    e.clear();
    let a = leaf(&mut e, 10.);
    let b = leaf(&mut e, 20.);
    let swapped = e.new_node(&S::new().row().w(100.).0, &[b, a]);
    e.compute(swapped, size(300., 300.));
    e.clear();
    let a2 = leaf(&mut e, 10.);
    let b2 = leaf(&mut e, 20.);
    let row = e.new_node(&S::new().row().w(100.).0, &[a2, b2]);
    e.compute(row, size(300., 300.));
    assert_eq!(e.layout(b2).rect.left(), 10.);
    e.clear();
    let a3 = leaf(&mut e, 10.);
    let b3 = leaf(&mut e, 20.);
    let c3 = leaf(&mut e, 5.);
    let three = e.new_node(&S::new().row().w(100.).0, &[a3, b3, c3]);
    e.compute(three, size(300., 300.));
    assert_eq!(e.memo_stats().hits, 1);
    assert_eq!(e.memo_stats().misses, 9);
}

/// A measured leaf that gave no key (an image whose size comes later, a field): its root is laid
/// out in every frame, its measure asked again.
#[test]
fn memo_never_keeps_a_leaf_without_key() {
    let mut e = LayoutEngine::new();
    let mut picture_height = 20.0f32;
    for _ in 0..3 {
        e.clear();
        let h = picture_height;
        let picture = e.new_leaf(
            &LayoutStyle::default(),
            Some(Box::new(move |_, _, _, _| size(40., h))),
        );
        let label = e.new_leaf_keyed(&S::new().h(10.).0, words_of(vec![30.]), 3);
        let root = e.new_node(&S::new().col().w(100.).0, &[picture, label]);
        e.compute(root, size(300., 300.));
        assert_eq!(e.layout(label).rect.top(), picture_height);
        assert!(e.measure_calls() > 0);
        picture_height += 15.; // its size arrives
    }
    assert_eq!(e.memo_stats(), MemoStats::default());
}

/// What a frame laid out or took from the memo stays for the next one; what it did not ask for
/// goes at the clear() after it.
#[test]
fn memo_forgets_what_a_frame_did_not_use() {
    let mut e = LayoutEngine::new();
    let row_of = |e: &mut LayoutEngine, width: f32| {
        let icon = e.new_leaf(&S::new().size(10., 10.).0, None);
        let text = e.new_leaf_keyed(&S::new().grow(1.).0, words_of(vec![20.]), 1);
        e.new_node(&S::new().row().w(width).0, &[icon, text])
    };
    e.clear();
    let r = row_of(&mut e, 100.);
    e.compute(r, size(300., 300.));
    let r = row_of(&mut e, 120.);
    e.compute(r, size(300., 300.));
    assert_eq!(e.memo_stats().kept, 2);
    e.clear(); // the next frame: only the first row
    let r = row_of(&mut e, 100.);
    e.compute(r, size(300., 300.));
    assert_eq!(e.memo_stats().hits, 1);
    assert_eq!(e.memo_stats().kept, 2); // the second goes at the next clear
    e.clear();
    assert_eq!(e.memo_stats().kept, 1);
    e.clear();
    assert_eq!(e.memo_stats().kept, 0);
    // Off: nothing is kept.
    e.set_memo_enabled(false);
    let r = row_of(&mut e, 100.);
    e.compute(r, size(300., 300.));
    assert_eq!(e.memo_stats().kept, 0);
}
