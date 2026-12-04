//! tst_atrament_layout's tenThousandNodes: a list of 2500 rows, each an icon, a text that takes
//! the rest and a trailing mark (10 001 nodes, one measured leaf a row) — the rects and the
//! measure calls (two a text, as the C++ engine's). Its time: `examples/bench.rs`.

mod support;

use atrament_base::{Rect, size};
use atrament_layout::*;
use support::*;

#[test]
fn ten_thousand_nodes() {
    let mut e = LayoutEngine::new();
    let mut rows = Vec::new();
    for i in 0..2500 {
        let icon = e.new_leaf(&S::new().size(24., 24.).shrink(0.).0, None);
        let label = e.new_leaf(
            &S::new().grow(1.).0,
            Some(words_of(vec![40., 55., 30., (20 + i % 50) as f32])),
        );
        let trailing = e.new_leaf(&S::new().size(16., 16.).shrink(0.).0, None);
        rows.push(
            e.new_node(
                &S::new()
                    .row()
                    .pad(8.)
                    .gap(0., 8.)
                    .items(AlignItems::Center)
                    .0,
                &[icon, label, trailing],
            ),
        );
    }
    let root = e.new_node(&S::new().col().w(800.).0, &rows);
    assert_eq!(e.node_count(), 10001);
    e.compute(root, size(800., 600.));
    let last = *rows.last().unwrap();
    assert_eq!(e.layout(root).rect, Rect::from_xywh(0., 0., 800., 100000.));
    assert_eq!(e.layout(rows[0]).rect, Rect::from_xywh(0., 0., 800., 40.));
    assert_eq!(e.layout(last).rect, Rect::from_xywh(0., 99960., 800., 40.));
    assert_eq!(e.layout(last - 3).rect, Rect::from_xywh(8., 8., 24., 24.)); // its icon
    assert_eq!(
        e.layout(last - 2).rect,
        Rect::from_xywh(40., 10., 728., 20.)
    ); // its text
    assert_eq!(
        e.layout(last - 1).rect,
        Rect::from_xywh(776., 12., 16., 16.)
    );
    assert_eq!(e.measure_calls(), 5000);
}
