//! `tests/atrament/layout/tst_atrament_layout.cpp`, ported: the flexbox algorithm against
//! hand-computed CSS results (what a browser gives for the same HTML and CSS with `box-sizing:
//! border-box`), measured leaves, caching, malformed input. (browserScenes: `tests/browser.rs`;
//! tenThousandNodes: `tests/speed.rs` and `examples/bench.rs`; the memo: `tests/memo.rs`.)

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use atrament_base::{Edges, Point, Rect, Size, size};
use atrament_layout::*;
use support::*;

const AUTO: Length = Length::Auto;

fn node(e: &mut LayoutEngine, style: S, children: &[NodeId]) -> NodeId {
    e.new_node(&style.0, children)
}

fn leaf(e: &mut LayoutEngine, style: S) -> NodeId {
    e.new_leaf(&style.0, None)
}

fn text(e: &mut LayoutEngine, style: S, measure: MeasureFunction) -> NodeId {
    e.new_leaf(&style.0, Some(measure))
}

fn window() -> Size {
    size(800., 600.)
}

/// Within 0.01 px.
#[track_caller]
fn check(e: &LayoutEngine, n: NodeId, x: f32, y: f32, w: f32, h: f32) {
    check_rect(e.layout(n).rect, Rect::from_xywh(x, y, w, h));
}

#[track_caller]
fn check_rect(actual: Rect, expected: Rect) {
    let same = |a: f32, b: f32| (a - b).abs() <= 0.01;
    assert!(
        same(actual.left(), expected.left())
            && same(actual.top(), expected.top())
            && same(actual.width(), expected.width())
            && same(actual.height(), expected.height()),
        "got {actual:?}, expected {expected:?}"
    );
}

fn finite_rect(r: Rect) -> bool {
    r.left().is_finite()
        && r.top().is_finite()
        && r.width().is_finite()
        && r.height().is_finite()
        && r.width() >= 0.
        && r.height() >= 0.
}

/// A text whose word wider than the width it is laid out at breaks into pieces of 8 px: narrow,
/// it grows tall.
fn brittle(word: f32) -> MeasureFunction {
    Box::new(move |kw, _kh, aw, _ah| {
        let width = match (kw, aw) {
            (Some(k), _) => k,
            (None, AvailableSpace::Definite(a)) => word.min(a),
            (None, AvailableSpace::MinContent) => 8.,
            (None, AvailableSpace::MaxContent) => word,
        };
        let lines = if width >= word {
            1.
        } else {
            (word / width.max(8.)).ceil()
        };
        size(width, lines * 20.)
    })
}

#[test]
fn empty_and_invalid() {
    let mut e = LayoutEngine::new();
    e.compute(0, size(100., 100.)); // no nodes at all
    assert_eq!(e.node_count(), 0);
    assert_eq!(e.layout(7).rect, Rect::default());
    assert_eq!(e.absolute(7), Rect::default());
    assert_eq!(e.parent(7), NO_NODE);
    assert_eq!(e.measure_calls(), 0);
    // An empty auto-sized container takes no space; at 100 % it fills the window.
    let empty = node(&mut e, S::new(), &[]);
    let full = node(&mut e, S::new().wl(pct(100.)).hl(pct(100.)), &[]);
    e.compute(empty, window());
    check(&e, empty, 0., 0., 0., 0.);
    e.compute(full, window());
    check(&e, full, 0., 0., 800., 600.);
    // Children that do not exist yet, or have a parent already, are left out.
    let a = node(&mut e, S::new().size(10., 10.), &[]);
    let first = node(&mut e, S::new().size(100., 100.), &[a, 999, a]);
    let second = node(&mut e, S::new().size(100., 100.), &[a]);
    assert_eq!(e.parent(a), first);
    e.compute(second, window());
    check(&e, second, 0., 0., 100., 100.);
}

#[test]
fn fixed_sizes() {
    let mut e = LayoutEngine::new();
    let a = leaf(&mut e, S::new().size(50., 20.));
    let b = leaf(&mut e, S::new().size(70., 30.));
    let row = node(&mut e, S::new().row().size(400., 100.), &[a, b]);
    e.compute(row, window());
    check(&e, row, 0., 0., 400., 100.);
    check(&e, a, 0., 0., 50., 20.);
    check(&e, b, 50., 0., 70., 30.);
    // A column stretches items without a width to its own.
    e.clear();
    let c = leaf(&mut e, S::new().h(20.));
    let d = leaf(&mut e, S::new().h(30.));
    let column = node(&mut e, S::new().col().size(400., 300.), &[c, d]);
    assert_eq!(column, 2); // ids start again from 0
    e.compute(column, window());
    check(&e, c, 0., 0., 400., 20.);
    check(&e, d, 0., 20., 400., 30.);
    assert_eq!(e.parent(c), column);
    assert_eq!(e.parent(column), NO_NODE);
}

#[test]
fn grow() {
    // Items: basis, grow, min and max (-1: auto); a row 600 wide.
    type Row = (
        &'static str,
        [f32; 3],
        [f32; 3],
        [f32; 3],
        [f32; 3],
        f32,
        [f32; 3],
        [f32; 3],
    );
    let rows: [Row; 7] = [
        (
            "equal from zero",
            [0., 0., 0.],
            [1., 1., 1.],
            [-1.; 3],
            [-1.; 3],
            0.,
            [200., 200., 200.],
            [0., 200., 400.],
        ),
        (
            "weighted",
            [100.; 3],
            [1., 2., 3.],
            [-1.; 3],
            [-1.; 3],
            0.,
            [150., 200., 250.],
            [0., 150., 350.],
        ),
        (
            "max freezes",
            [0.; 3],
            [1.; 3],
            [-1.; 3],
            [100., -1., -1.],
            0.,
            [100., 250., 250.],
            [0., 100., 350.],
        ),
        (
            "min freezes",
            [0., 0., -2.],
            [1., 1., 0.],
            [400., -1., -1.],
            [-1.; 3],
            0.,
            [400., 200., 0.],
            [0., 400., 0.],
        ),
        (
            "factors below one",
            [100., 100., -2.],
            [0.25, 0.25, 0.],
            [-1.; 3],
            [-1.; 3],
            0.,
            [200., 200., 0.],
            [0., 200., 0.],
        ),
        (
            "gaps",
            [0.; 3],
            [1.; 3],
            [-1.; 3],
            [-1.; 3],
            30.,
            [180.; 3],
            [0., 210., 420.],
        ),
        (
            "no grow",
            [100., 50., -2.],
            [0.; 3],
            [-1.; 3],
            [-1.; 3],
            0.,
            [100., 50., 0.],
            [0., 100., 0.],
        ),
    ];
    for (name, bases, grows, mins, maxs, gap, widths, xs) in rows {
        let mut e = LayoutEngine::new();
        let mut items = Vec::new();
        let count = if bases[2] == -2. { 2 } else { 3 }; // -2: a row of two
        for i in 0..count {
            let mut s = S::new().basis(bases[i]).grow(grows[i]).h(20.);
            if mins[i] >= 0. {
                s = s.min_w(px(mins[i]));
            }
            if maxs[i] >= 0. {
                s = s.max_w(px(maxs[i]));
            }
            items.push(leaf(&mut e, s));
        }
        let row = node(&mut e, S::new().row().size(600., 20.).gap(0., gap), &items);
        e.compute(row, window());
        for i in 0..count {
            let r = e.layout(items[i]).rect;
            assert!(
                (r.left() - xs[i]).abs() <= 0.01 && (r.width() - widths[i]).abs() <= 0.01,
                "{name}: item {i}: {r:?}"
            );
        }
    }
}

#[test]
fn shrink() {
    // Items: basis, shrink, min (-1: auto), horizontal padding; a row 300 wide (or `width`).
    type Row = (
        &'static str,
        f32,
        [f32; 2],
        [f32; 2],
        [f32; 2],
        [f32; 2],
        [f32; 2],
    );
    let rows: [Row; 7] = [
        (
            "scaled by base",
            300.,
            [200., 400.],
            [1., 1.],
            [-1., -1.],
            [0., 0.],
            [100., 200.],
        ),
        (
            "factors",
            300.,
            [200., 200.],
            [2., 1.],
            [-1., -1.],
            [0., 0.],
            [133.333, 166.667],
        ),
        (
            "min freezes",
            200.,
            [200., 200.],
            [1., 1.],
            [150., -1.],
            [0., 0.],
            [150., 50.],
        ),
        (
            "shrink 0",
            300.,
            [200., 200.],
            [0., 1.],
            [-1., -1.],
            [0., 0.],
            [200., 100.],
        ),
        (
            "inner base size",
            300.,
            [200., 400.],
            [1., 1.],
            [-1., -1.],
            [20., 0.],
            [114.286, 185.714],
        ),
        (
            "all frozen overflow",
            300.,
            [200., 200.],
            [0., 0.],
            [-1., -1.],
            [0., 0.],
            [200., 200.],
        ),
        (
            "padding floor",
            20.,
            [100., 100.],
            [1., 1.],
            [-1., -1.],
            [20., 0.],
            [40., 0.],
        ),
    ];
    for (name, width, bases, shrinks, mins, paddings, widths) in rows {
        let mut e = LayoutEngine::new();
        let mut items = Vec::new();
        for i in 0..2 {
            let mut s = S::new()
                .basis(bases[i])
                .shrink(shrinks[i])
                .h(20.)
                .pad_e(Edges::symmetric(0., paddings[i]));
            if mins[i] >= 0. {
                s = s.min_w(px(mins[i]));
            }
            items.push(leaf(&mut e, s));
        }
        let row = node(&mut e, S::new().row().size(width, 20.), &items);
        e.compute(row, window());
        let mut x = 0.;
        for i in 0..2 {
            let r = e.layout(items[i]).rect;
            assert!(
                (r.left() - x).abs() <= 0.01 && (r.width() - widths[i]).abs() <= 0.01,
                "{name}: item {i}: {r:?}"
            );
            x += widths[i];
        }
    }
}

/// CSS 4.5: a flex item's automatic minimum size is its min-content size — a text shrinks only to
/// its longest word — and 0 for a scroll container.
#[test]
fn automatic_minimum_of_text() {
    let mut e = LayoutEngine::new();
    // Words 60, 40, 80: max-content 200, min-content 80.
    let t = text(&mut e, S::new(), words_of(vec![60., 40., 80.]));
    let row = node(&mut e, S::new().row().w(50.), &[t]);
    e.compute(row, window());
    check(&e, t, 0., 0., 80., 60.); // one word a line at 80
    check(&e, row, 0., 0., 50., 60.);
    // Overflow hidden: no automatic minimum, it shrinks to the row.
    e.clear();
    let t = text(
        &mut e,
        S::new().overflow(Overflow::Hidden),
        words_of(vec![60., 40., 80.]),
    );
    let row = node(&mut e, S::new().row().w(50.), &[t]);
    e.compute(row, window());
    check(&e, t, 0., 0., 50., 60.);
    // An explicit min-width: 0 too.
    e.clear();
    let t = text(
        &mut e,
        S::new().min_w(px(0.)),
        words_of(vec![60., 40., 80.]),
    );
    let row = node(&mut e, S::new().row().w(50.), &[t]);
    e.compute(row, window());
    check(&e, t, 0., 0., 50., 60.);
    // Beside an icon that does not shrink: 150 left, "60 40" and "80" on two lines.
    e.clear();
    let icon = leaf(&mut e, S::new().size(50., 20.).shrink(0.));
    let t = text(&mut e, S::new(), words_of(vec![60., 40., 80.]));
    let row = node(&mut e, S::new().row().w(200.), &[icon, t]);
    e.compute(row, window());
    check(&e, icon, 0., 0., 50., 20.);
    check(&e, t, 50., 0., 150., 40.);
    check(&e, row, 0., 0., 200., 40.);
}

#[test]
fn scroll_container_does_not_push_parent() {
    // A header and a scrolled list of 20 rows of 50 in a column 300 high: the list takes what the
    // header leaves (its automatic minimum is 0), its content stays 1000 high.
    let build = |e: &mut LayoutEngine, overflow: Overflow, root: S| {
        e.clear();
        let header = leaf(e, S::new().h(50.).shrink(0.));
        let rows: Vec<NodeId> = (0..20)
            .map(|_| leaf(e, S::new().h(50.).shrink(0.)))
            .collect();
        let list = node(e, S::new().col().grow(1.).overflow(overflow), &rows);
        let r = node(e, root, &[header, list]);
        (r, header, list, rows)
    };
    let mut e = LayoutEngine::new();
    let (root, header, list, rows) =
        build(&mut e, Overflow::Scroll, S::new().col().size(200., 300.));
    e.compute(root, window());
    check(&e, header, 0., 0., 200., 50.);
    check(&e, list, 0., 50., 200., 250.);
    check(&e, *rows.last().unwrap(), 0., 950., 200., 50.);
    assert_eq!(e.layout(list).content_size, size(200., 1000.));
    // The same under a max-height instead of a height.
    let (root, _, list, _) = build(
        &mut e,
        Overflow::Hidden,
        S::new().col().w(200.).max_h(px(300.)),
    );
    e.compute(root, window());
    check(&e, root, 0., 0., 200., 300.);
    check(&e, list, 0., 50., 200., 250.);
    // Without overflow the list's automatic minimum is its content: it overflows the column.
    let (root, _, list, _) = build(&mut e, Overflow::Visible, S::new().col().size(200., 300.));
    e.compute(root, window());
    check(&e, list, 0., 50., 200., 1000.);
}

#[test]
fn column_height_follows_wrapped_text() {
    let mut e = LayoutEngine::new();
    let first = text(&mut e, S::new(), words(10, 50.));
    let second = text(&mut e, S::new().margin(5., 0., 0., 0.), words(3, 50.));
    let column = node(&mut e, S::new().col().w(200.).pad(10.), &[first, second]);
    e.compute(column, window());
    check(&e, first, 10., 10., 180., 80.);
    check(&e, second, 10., 95., 180., 20.);
    check(&e, column, 0., 0., 200., 125.);
    assert!(e.measure_calls() <= 4, "{}", e.measure_calls());
}

#[test]
fn icon_and_wrapping_text() {
    let mut e = LayoutEngine::new();
    let icon = leaf(&mut e, S::new().size(24., 24.).shrink(0.));
    let t = text(&mut e, S::new().grow(1.), words(10, 40.));
    let row = node(
        &mut e,
        S::new().row().w(300.).gap(0., 8.).items(AlignItems::Center),
        &[icon, t],
    );
    e.compute(row, window());
    check(&e, row, 0., 0., 300., 40.);
    check(&e, icon, 0., 8., 24., 24.);
    check(&e, t, 32., 0., 268., 40.);
    assert!(e.measure_calls() <= 3, "{}", e.measure_calls());
    // The same text in a narrower row: 68 wide, one word a line.
    e.clear();
    let icon = leaf(&mut e, S::new().size(24., 24.).shrink(0.));
    let t = text(&mut e, S::new().grow(1.), words(10, 40.));
    let row = node(&mut e, S::new().row().w(100.).gap(0., 8.), &[icon, t]);
    e.compute(row, window());
    check(&e, t, 32., 0., 68., 200.);
    check(&e, icon, 0., 0., 24., 24.);
}

#[test]
fn nested_ten_deep() {
    let mut e = LayoutEngine::new();
    let t = text(&mut e, S::new(), words(5, 30.));
    let mut inner = t;
    let mut levels = Vec::new(); // innermost first
    for level in (1..=9).rev() {
        let d = if level % 2 == 1 {
            FlexDirection::Column
        } else {
            FlexDirection::Row
        };
        inner = node(&mut e, S::new().dir(d).pad(1.), &[inner]);
        levels.push(inner);
    }
    let root = node(&mut e, S::new().row().size(400., 300.).pad(1.), &[inner]);
    e.compute(root, window());
    assert_eq!(e.absolute(t), Rect::from_xywh(10., 10., 190., 20.));
    let widths = [192., 194., 196., 198., 200., 202., 204., 206., 208.];
    let heights = [22., 24., 26., 28., 30., 32., 34., 36., 298.];
    for (i, &l) in levels.iter().enumerate() {
        check(&e, l, 1., 1., widths[i], heights[i]);
    }
    assert!(e.measure_calls() <= 12, "{}", e.measure_calls());
    // Ten more levels: still a handful of calls, not twice as many per level.
    e.clear();
    let t2 = text(&mut e, S::new(), words(5, 30.));
    let mut inner = t2;
    for level in (1..=19).rev() {
        let d = if level % 2 == 1 {
            FlexDirection::Column
        } else {
            FlexDirection::Row
        };
        inner = node(&mut e, S::new().dir(d).pad(1.), &[inner]);
    }
    let root2 = node(&mut e, S::new().row().size(400., 300.).pad(1.), &[inner]);
    e.compute(root2, window());
    assert_eq!(e.absolute(t2), Rect::from_xywh(20., 20., 190., 20.));
    assert!(e.measure_calls() <= 12, "{}", e.measure_calls());
}

#[test]
fn container_sized_by_content() {
    let mut e = LayoutEngine::new();
    let a = leaf(&mut e, S::new().size(50., 20.));
    let b = leaf(&mut e, S::new().size(70., 30.));
    let root = node(&mut e, S::new().row(), &[a, b]);
    e.compute(root, window());
    check(&e, root, 0., 0., 120., 30.);
    check(&e, b, 50., 0., 70., 30.);
    // Its min-width and max-width: at most 100, the empty items shrink by their base sizes.
    e.clear();
    let a = leaf(&mut e, S::new().size(50., 20.));
    let b = leaf(&mut e, S::new().size(70., 30.));
    let root = node(&mut e, S::new().row().min_w(px(200.)), &[a, b]);
    e.compute(root, window());
    check(&e, root, 0., 0., 200., 30.);
    e.clear();
    let a = leaf(&mut e, S::new().size(50., 20.));
    let b = leaf(&mut e, S::new().size(70., 30.));
    let root = node(
        &mut e,
        S::new().row().max_w(px(100.)).min_h(px(50.)),
        &[a, b],
    );
    e.compute(root, window());
    check(&e, root, 0., 0., 100., 50.);
    check(&e, a, 0., 0., 41.667, 20.);
    check(&e, b, 41.667, 0., 58.333, 30.);
    // A column: the sum of the heights, the widest width.
    e.clear();
    let a = leaf(&mut e, S::new().size(50., 20.));
    let b = leaf(&mut e, S::new().size(70., 30.));
    let root = node(&mut e, S::new().col(), &[a, b]);
    e.compute(root, window());
    check(&e, root, 0., 0., 70., 50.);
    // A column around a text: the text's width, at most the window's.
    e.clear();
    let t = text(&mut e, S::new(), words(3, 50.));
    let root = node(&mut e, S::new().col().pad(5.), &[t]);
    e.compute(root, window());
    check(&e, root, 0., 0., 180., 30.);
    check(&e, t, 5., 5., 170., 20.);
    e.clear();
    let t = text(&mut e, S::new(), words(10, 50.));
    let root = node(&mut e, S::new().col(), &[t]);
    e.compute(root, size(300., 600.));
    check(&e, root, 0., 0., 300., 40.); // fit-content: the window's width, five words a line
}

#[test]
fn fit_content_row_wraps() {
    let mut e = LayoutEngine::new();
    let t = text(&mut e, S::new(), words(10, 50.));
    let row = node(&mut e, S::new().row().self_(AlignItems::FlexStart), &[t]);
    let column = node(&mut e, S::new().col().w(300.), &[row]);
    e.compute(column, window());
    check(&e, row, 0., 0., 300., 40.);
    check(&e, t, 0., 0., 300., 40.);
    check(&e, column, 0., 0., 300., 40.);
    e.clear();
    let t = text(&mut e, S::new(), words(3, 50.));
    let row = node(&mut e, S::new().row().self_(AlignItems::Center), &[t]);
    let column = node(&mut e, S::new().col().w(300.), &[row]);
    e.compute(column, window());
    check(&e, row, 65., 0., 170., 20.);
}

#[test]
fn fit_content_column_height_at_its_width() {
    let mut e = LayoutEngine::new();
    let para = text(&mut e, S::new(), words(4, 50.));
    let text1 = text(&mut e, S::new(), words(2, 50.));
    let cell = S::new().col().basis(0.).grow(1.).min_w(px(0.));
    let cell1 = node(&mut e, cell.clone(), &[text1]);
    let text2 = text(&mut e, S::new(), words(2, 50.));
    let cell2 = node(&mut e, cell, &[text2]);
    let row = node(&mut e, S::new().row(), &[cell1, cell2]);
    let after = text(&mut e, S::new(), words(4, 50.));
    let column = node(
        &mut e,
        S::new().col().self_(AlignItems::FlexStart),
        &[para, row, after],
    );
    let root = node(&mut e, S::new().col().w(600.), &[column]);
    e.compute(root, window());
    let width = e.layout(column).rect.width();
    assert!(width >= 200., "{width}");
    check(&e, para, 0., 0., width, 20.);
    assert_eq!(e.layout(row).rect.top(), 20.);
    let row_height = e.layout(row).rect.height();
    assert_eq!(e.layout(after).rect.top(), 20. + row_height);
    assert_eq!(e.layout(column).rect.height(), 20. + row_height + 20.);
    // The cells at half the column each: their two words on one line.
    assert_eq!(row_height, if width / 2. >= 100. { 20. } else { 40. });
}

#[test]
fn fit_content_item_with_brittle_cells() {
    let mut e = LayoutEngine::new();
    let first = text(&mut e, S::new(), words_of(vec![50., 60., 60.]));
    let cell = S::new()
        .col()
        .basis(0.)
        .grow(1.)
        .min_w(px(0.))
        .pad_e(Edges::symmetric(4., 8.));
    let text1 = text(&mut e, S::new(), brittle(40.));
    let cell1 = node(&mut e, cell.clone(), &[text1]);
    let text2 = text(&mut e, S::new(), brittle(64.));
    let cell2 = node(&mut e, cell, &[text2]);
    let cells = node(&mut e, S::new().row(), &[cell1, cell2]);
    let table = node(&mut e, S::new().col(), &[cells]);
    let last = text(&mut e, S::new(), words_of(vec![80., 80.]));
    let bubble = node(
        &mut e,
        S::new().col().pad_e(Edges::symmetric(9., 12.)),
        &[first, table, last],
    );
    let item = node(
        &mut e,
        S::new().col().min_w(px(0.)).max_w(px(560.)),
        &[bubble],
    );
    let row = node(&mut e, S::new().row(), &[item]);
    let root = node(&mut e, S::new().col().w(600.), &[row]);
    e.compute(root, window());
    assert_eq!(e.layout(table).rect.height(), 28.); // (one line and the cells' padding)
    assert_eq!(e.layout(bubble).rect.height(), 9. + 20. + 28. + 20. + 9.);
}

#[test]
fn fit_content_item_of_a_row_height_at_its_width() {
    let mut e = LayoutEngine::new();
    let first = text(&mut e, S::new(), words_of(vec![50., 60., 60.]));
    let cell = S::new().col().basis(0.).grow(1.).min_w(px(0.));
    let text1 = text(&mut e, S::new(), words(1, 40.));
    let cell1 = node(&mut e, cell.clone(), &[text1]);
    let text2 = text(&mut e, S::new(), words(1, 60.));
    let cell2 = node(&mut e, cell, &[text2]);
    let cells = node(&mut e, S::new().row(), &[cell1, cell2]);
    let last = text(&mut e, S::new(), words_of(vec![80., 80.]));
    let bubble = node(&mut e, S::new().col(), &[first, cells, last]);
    let item = node(
        &mut e,
        S::new().col().min_w(px(0.)).max_w(px(560.)),
        &[bubble],
    );
    let row = node(&mut e, S::new().row(), &[item]);
    let root = node(&mut e, S::new().col().w(600.), &[row]);
    e.compute(root, window());
    let width = e.layout(item).rect.width();
    assert_eq!(e.layout(first).rect.height(), 20.);
    let cells_height = e.layout(cells).rect.height();
    check(&e, last, 0., 20. + cells_height, width, 20.);
    assert_eq!(e.layout(bubble).rect.height(), 20. + cells_height + 20.);
}

#[test]
fn justify_content() {
    use JustifyContent::*;
    let rows = [
        ("flex-start", FlexStart, 50., 0., 50.),
        ("flex-end", FlexEnd, 50., 200., 250.),
        ("center", Center, 50., 100., 150.),
        ("space-between", SpaceBetween, 50., 0., 250.),
        ("space-around", SpaceAround, 50., 50., 200.),
        ("space-evenly", SpaceEvenly, 50., 66.667, 183.333),
        // Two of 200 that do not shrink: center overflows both ways, the space-* values fall back
        // to flex-start (space-around and space-evenly to safe center, as in browsers).
        ("overflow flex-start", FlexStart, 200., 0., 200.),
        ("overflow flex-end", FlexEnd, 200., -100., 100.),
        ("overflow center", Center, 200., -50., 150.),
        ("overflow space-between", SpaceBetween, 200., 0., 200.),
        ("overflow space-around", SpaceAround, 200., 0., 200.),
        ("overflow space-evenly", SpaceEvenly, 200., 0., 200.),
    ];
    for (name, justify, item_width, first_x, second_x) in rows {
        let mut e = LayoutEngine::new();
        let a = leaf(&mut e, S::new().size(item_width, 50.).shrink(0.));
        let b = leaf(&mut e, S::new().size(item_width, 50.).shrink(0.));
        let row = node(
            &mut e,
            S::new().row().size(300., 50.).justify(justify),
            &[a, b],
        );
        e.compute(row, window());
        let (ra, rb) = (e.layout(a).rect, e.layout(b).rect);
        assert!(
            (ra.left() - first_x).abs() <= 0.01 && (rb.left() - second_x).abs() <= 0.01,
            "{name}: {} {}",
            ra.left(),
            rb.left()
        );
    }
}

#[test]
fn auto_margins() {
    let two_items = |margin_a: LengthEdges, justify: JustifyContent, width: f32| {
        let mut e = LayoutEngine::new();
        let a = leaf(
            &mut e,
            S::new().size(width, 50.).shrink(0.).margin_l(margin_a),
        );
        let b = leaf(&mut e, S::new().size(width, 50.).shrink(0.));
        let row = node(
            &mut e,
            S::new().row().size(300., 100.).justify(justify),
            &[a, b],
        );
        e.compute(row, window());
        (e.layout(a).rect, e.layout(b).rect)
    };
    let edges = LengthEdges::new;
    let (z, fs) = (px(0.), JustifyContent::FlexStart);
    // margin-right: auto pushes the next item to the end.
    let (a, b) = two_items(edges(z, AUTO, z, z), fs, 50.);
    check_rect(a, Rect::from_xywh(0., 0., 50., 50.));
    check_rect(b, Rect::from_xywh(250., 0., 50., 50.));
    // Both sides auto share the 200: 100 each.
    let (a, b) = two_items(edges(z, AUTO, z, AUTO), fs, 50.);
    check_rect(a, Rect::from_xywh(100., 0., 50., 50.));
    check_rect(b, Rect::from_xywh(250., 0., 50., 50.));
    // Auto margins take the free space before justify-content.
    let (a, _) = two_items(edges(z, z, z, AUTO), JustifyContent::Center, 50.);
    check_rect(a, Rect::from_xywh(200., 0., 50., 50.));
    // In the cross axis: auto top pushes down, both centre (and keep it from stretching).
    let (a, _) = two_items(edges(AUTO, z, z, z), fs, 50.);
    check_rect(a, Rect::from_xywh(0., 50., 50., 50.));
    let (a, _) = two_items(edges(AUTO, z, AUTO, z), fs, 50.);
    check_rect(a, Rect::from_xywh(0., 25., 50., 50.));
    // No free space: the auto margins are 0.
    let (a, b) = two_items(edges(z, z, z, AUTO), fs, 200.);
    check_rect(a, Rect::from_xywh(0., 0., 200., 50.));
    check_rect(b, Rect::from_xywh(200., 0., 200., 50.));
    // An item without a height and auto cross margins is not stretched: centred at its content.
    let mut e = LayoutEngine::new();
    let c = text(
        &mut e,
        S::new().w(50.).margin_l(edges(AUTO, z, AUTO, z)),
        words(1, 30.),
    );
    let row = node(&mut e, S::new().row().size(300., 100.), &[c]);
    e.compute(row, window());
    check(&e, c, 0., 40., 50., 20.);
}

#[test]
fn align_items() {
    use AlignItems::*;
    // One item 50 wide in a row 300 × 100; height and max-height -1: auto / none.
    let rows = [
        (
            "stretch",
            Stretch,
            Auto,
            -1.,
            -1.,
            0.,
            0.,
            (0., 0., 50., 100.),
        ),
        (
            "stretch keeps a height",
            Stretch,
            Auto,
            40.,
            -1.,
            0.,
            0.,
            (0., 0., 50., 40.),
        ),
        (
            "stretch to max-height",
            Stretch,
            Auto,
            -1.,
            70.,
            0.,
            0.,
            (0., 0., 50., 70.),
        ),
        (
            "stretch within margins",
            Stretch,
            Auto,
            -1.,
            -1.,
            10.,
            5.,
            (0., 10., 50., 85.),
        ),
        (
            "flex-start",
            FlexStart,
            Auto,
            40.,
            -1.,
            0.,
            0.,
            (0., 0., 50., 40.),
        ),
        (
            "flex-start, content height",
            FlexStart,
            Auto,
            -1.,
            -1.,
            0.,
            0.,
            (0., 0., 50., 20.),
        ),
        (
            "flex-end",
            FlexEnd,
            Auto,
            40.,
            -1.,
            0.,
            0.,
            (0., 60., 50., 40.),
        ),
        (
            "flex-end with margin",
            FlexEnd,
            Auto,
            40.,
            -1.,
            0.,
            10.,
            (0., 50., 50., 40.),
        ),
        (
            "center",
            Center,
            Auto,
            40.,
            -1.,
            0.,
            0.,
            (0., 30., 50., 40.),
        ),
        (
            "baseline as flex-start",
            Baseline,
            Auto,
            40.,
            -1.,
            0.,
            0.,
            (0., 0., 50., 40.),
        ),
        (
            "align-self wins",
            Center,
            FlexEnd,
            40.,
            -1.,
            0.,
            0.,
            (0., 60., 50., 40.),
        ),
        (
            "align-self stretch",
            Center,
            Stretch,
            -1.,
            -1.,
            0.,
            0.,
            (0., 0., 50., 100.),
        ),
    ];
    for (name, items, self_, height, max_height, top, bottom, (x, y, w, h)) in rows {
        let mut e = LayoutEngine::new();
        let mut s = S::new().w(50.).self_(self_).margin(top, 0., bottom, 0.);
        if height >= 0. {
            s = s.h(height);
        }
        if max_height >= 0. {
            s = s.max_h(px(max_height));
        }
        let item = text(&mut e, s, words(1, 30.)); // content: 30 × 20
        let row = node(
            &mut e,
            S::new().row().size(300., 100.).items(items),
            &[item],
        );
        e.compute(row, window());
        let r = e.layout(item).rect;
        let want = Rect::from_xywh(x, y, w, h);
        let same = |a: f32, b: f32| (a - b).abs() <= 0.01;
        assert!(
            same(r.left(), x) && same(r.top(), y) && same(r.width(), w) && same(r.height(), h),
            "{name}: {r:?} vs {want:?}"
        );
    }
}

#[test]
fn reverse_directions() {
    let mut e = LayoutEngine::new();
    // row-reverse: the first item at the right, its right margin towards the edge.
    let a = leaf(&mut e, S::new().size(50., 50.).margin(0., 10., 0., 0.));
    let b = leaf(&mut e, S::new().size(70., 50.));
    let row = node(
        &mut e,
        S::new().dir(FlexDirection::RowReverse).size(300., 50.),
        &[a, b],
    );
    e.compute(row, window());
    check(&e, a, 240., 0., 50., 50.);
    check(&e, b, 170., 0., 70., 50.);
    // justify-content: flex-end packs them at the left (the main end).
    e.clear();
    let a = leaf(&mut e, S::new().size(50., 50.).margin(0., 10., 0., 0.));
    let b = leaf(&mut e, S::new().size(70., 50.));
    let row = node(
        &mut e,
        S::new()
            .dir(FlexDirection::RowReverse)
            .size(300., 50.)
            .justify(JustifyContent::FlexEnd),
        &[a, b],
    );
    e.compute(row, window());
    check(&e, b, 0., 0., 70., 50.);
    check(&e, a, 70., 0., 50., 50.);
    // column-reverse inside padding.
    e.clear();
    let a = leaf(&mut e, S::new().h(30.));
    let b = leaf(&mut e, S::new().h(40.));
    let column = node(
        &mut e,
        S::new()
            .dir(FlexDirection::ColumnReverse)
            .size(50., 200.)
            .pad(10.),
        &[a, b],
    );
    e.compute(column, window());
    check(&e, a, 10., 160., 30., 30.);
    check(&e, b, 10., 120., 30., 40.);
}

#[test]
fn gaps() {
    let mut e = LayoutEngine::new();
    let items: Vec<NodeId> = (0..3)
        .map(|_| leaf(&mut e, S::new().size(50., 20.)))
        .collect();
    let row = node(&mut e, S::new().row().w(300.).gap(0., 10.), &items);
    e.compute(row, window());
    check(&e, items[0], 0., 0., 50., 20.);
    check(&e, items[1], 60., 0., 50., 20.);
    check(&e, items[2], 120., 0., 50., 20.);
    check(&e, row, 0., 0., 300., 20.);
    e.clear();
    let items: Vec<NodeId> = (0..3)
        .map(|_| leaf(&mut e, S::new().size(50., 20.)))
        .collect();
    let column = node(&mut e, S::new().col().gap(5., 0.), &items);
    e.compute(column, window());
    check(&e, items[2], 0., 50., 50., 20.);
    check(&e, column, 0., 0., 50., 70.);
    // Wrapping: three fit 170 exactly with two gaps of 10, the rest go to a line 5 lower.
    e.clear();
    let items: Vec<NodeId> = (0..5)
        .map(|_| leaf(&mut e, S::new().size(50., 20.)))
        .collect();
    let row = node(&mut e, S::new().row().wrap().w(170.).gap(5., 10.), &items);
    e.compute(row, window());
    check(&e, items[2], 120., 0., 50., 20.);
    check(&e, items[3], 0., 25., 50., 20.);
    check(&e, items[4], 60., 25., 50., 20.);
    check(&e, row, 0., 0., 170., 45.);
}

#[test]
fn wrap_and_align_content() {
    use AlignContent::*;
    // Items 80 wide in a wrapping row 200 × 200: lines of two, two, one; heights 30, 50 | 20, 40
    // | auto (an empty item: 0). Lines 50, 40 and 0: 110 free.
    let rows = [
        ("flex-start", FlexStart, [0., 50., 90.], 0.),
        ("flex-end", FlexEnd, [110., 160., 200.], 0.),
        ("center", Center, [55., 105., 145.], 0.),
        ("space-between", SpaceBetween, [0., 105., 200.], 0.),
        ("space-around", SpaceAround, [18.333, 105., 181.667], 0.),
        // Each line 36.667 taller; the auto-height item stretches to its line.
        ("stretch", Stretch, [0., 86.667, 163.333], 36.667),
    ];
    for (name, align, ys, last_height) in rows {
        let mut e = LayoutEngine::new();
        let mut items: Vec<NodeId> = [30., 50., 20., 40.]
            .iter()
            .map(|&h| leaf(&mut e, S::new().size(80., h)))
            .collect();
        items.push(leaf(&mut e, S::new().w(80.)));
        let row = node(
            &mut e,
            S::new().row().wrap().size(200., 200.).content(align),
            &items,
        );
        e.compute(row, window());
        let want = [
            (0., ys[0], 30.),
            (80., ys[0], 50.),
            (0., ys[1], 20.),
            (80., ys[1], 40.),
            (0., ys[2], last_height),
        ];
        for (i, (x, y, h)) in want.iter().enumerate() {
            let r = e.layout(items[i]).rect;
            assert!(
                (r.left() - x).abs() <= 0.01
                    && (r.top() - y).abs() <= 0.01
                    && (r.height() - h).abs() <= 0.01,
                "{name}: item {i}: {r:?}"
            );
        }
    }
}

#[test]
fn align_content_overflow() {
    use AlignContent::*;
    // Two lines of 40 in a wrapping row 50 high: 30 too much.
    for (align, first_y) in [
        (FlexStart, 0.),
        (FlexEnd, -30.),
        (Center, -15.),
        (SpaceBetween, 0.),
        (SpaceAround, 0.),
        (Stretch, 0.),
    ] {
        let mut e = LayoutEngine::new();
        let items: Vec<NodeId> = (0..4)
            .map(|_| leaf(&mut e, S::new().size(80., 40.)))
            .collect();
        let row = node(
            &mut e,
            S::new().row().wrap().size(200., 50.).content(align),
            &items,
        );
        e.compute(row, window());
        let (a, c) = (e.layout(items[0]).rect, e.layout(items[2]).rect);
        assert!(
            (a.top() - first_y).abs() <= 0.01 && (c.top() - first_y - 40.).abs() <= 0.01,
            "{align:?}: {a:?} {c:?}"
        );
    }
}

#[test]
fn column_wrap() {
    let mut e = LayoutEngine::new();
    let items: Vec<NodeId> = (0..4)
        .map(|_| leaf(&mut e, S::new().size(50., 40.)))
        .collect();
    let column = node(&mut e, S::new().col().wrap().h(100.), &items);
    e.compute(column, window());
    check(&e, items[1], 0., 40., 50., 40.);
    check(&e, items[2], 50., 0., 50., 40.);
    check(&e, items[3], 50., 40., 50., 40.);
    check(&e, column, 0., 0., 100., 100.);
    // With only a max-height it breaks there and is as high as its longest line.
    e.clear();
    let items: Vec<NodeId> = (0..4)
        .map(|_| leaf(&mut e, S::new().size(50., 40.)))
        .collect();
    let column = node(&mut e, S::new().col().wrap().max_h(px(100.)), &items);
    e.compute(column, window());
    check(&e, items[2], 50., 0., 50., 40.);
    check(&e, column, 0., 0., 100., 80.);
    // With an auto height and no max it is one line: an auto block size is the content's.
    e.clear();
    let items: Vec<NodeId> = (0..4)
        .map(|_| leaf(&mut e, S::new().size(50., 40.)))
        .collect();
    let column = node(&mut e, S::new().col().wrap(), &items);
    e.compute(column, size(800., 100.));
    check(&e, items[3], 0., 120., 50., 40.);
    check(&e, column, 0., 0., 50., 160.);
}

#[test]
fn percentages() {
    let mut e = LayoutEngine::new();
    let a = leaf(&mut e, S::new().wl(pct(50.)).hl(pct(25.)));
    let b = leaf(&mut e, S::new().basis_l(pct(25.)).hl(pct(100.)));
    let c = leaf(
        &mut e,
        S::new()
            .size(20., 20.)
            .margin_l(LengthEdges::new(pct(5.), px(0.), px(0.), pct(10.))),
    );
    let row = node(&mut e, S::new().row().size(400., 200.), &[a, b, c]);
    e.compute(row, window());
    check(&e, a, 0., 0., 200., 50.);
    check(&e, b, 200., 0., 100., 200.);
    check(&e, c, 340., 20., 20., 20.);
    // In a column of auto height: a height of 50 % behaves as auto, a width of 50 % resolves, a
    // min-height of 50 % is 0, a max-width of 25 % caps a stretched item.
    e.clear();
    let d = text(&mut e, S::new().hl(pct(50.)).min_h(pct(50.)), words(1, 30.));
    let f = leaf(&mut e, S::new().wl(pct(50.)).h(10.));
    let g = leaf(&mut e, S::new().max_w(pct(25.)).h(10.));
    let column = node(&mut e, S::new().col().w(400.), &[d, f, g]);
    e.compute(column, window());
    check(&e, d, 0., 0., 400., 20.);
    check(&e, f, 0., 20., 200., 10.);
    check(&e, g, 0., 30., 100., 10.);
    check(&e, column, 0., 0., 400., 40.);
    // The root's percentages are of the window.
    e.clear();
    let root = node(&mut e, S::new().wl(pct(50.)).hl(pct(10.)), &[]);
    e.compute(root, window());
    check(&e, root, 0., 0., 400., 60.);
}

#[test]
fn aspect_ratio() {
    let mut e = LayoutEngine::new();
    let a = leaf(&mut e, S::new().w(100.).ratio(2.));
    let b = leaf(&mut e, S::new().h(40.).ratio(0.5));
    let row = node(
        &mut e,
        S::new().row().size(400., 200.).items(AlignItems::FlexStart),
        &[a, b],
    );
    e.compute(row, window());
    check(&e, a, 0., 0., 100., 50.);
    check(&e, b, 100., 0., 20., 40.);
    // Stretched to a column's width (300): the height follows (100).
    e.clear();
    let a = leaf(&mut e, S::new().ratio(3.));
    let column = node(&mut e, S::new().col().w(300.), &[a]);
    e.compute(column, window());
    check(&e, a, 0., 0., 300., 100.);
    check(&e, column, 0., 0., 300., 100.);
    // Stretched to a row's height (60): the width follows (120).
    e.clear();
    let a = leaf(&mut e, S::new().ratio(2.));
    let b = leaf(&mut e, S::new().size(10., 10.));
    let row = node(&mut e, S::new().row().h(60.), &[a, b]);
    e.compute(row, window());
    check(&e, a, 0., 0., 120., 60.);
    check(&e, b, 120., 0., 10., 10.);
}

#[test]
fn padding_and_border() {
    let mut e = LayoutEngine::new();
    let a = leaf(&mut e, S::new().w(50.));
    let row = node(
        &mut e,
        S::new().row().size(300., 100.).pad(10.).border(5.),
        &[a],
    );
    e.compute(row, window());
    check(&e, a, 15., 15., 50., 70.);
    // An auto-sized column adds them to its content.
    e.clear();
    let a = leaf(&mut e, S::new().size(50., 20.));
    let column = node(&mut e, S::new().col().pad(8.).border(2.), &[a]);
    e.compute(column, window());
    check(&e, column, 0., 0., 70., 40.);
    check(&e, a, 10., 10., 50., 20.);
    // A border box is never smaller than its padding and border.
    e.clear();
    let a = leaf(
        &mut e,
        S::new().size(10., 10.).pad_e(Edges::symmetric(0., 20.)),
    );
    let row = node(
        &mut e,
        S::new().row().size(300., 100.).items(AlignItems::FlexStart),
        &[a],
    );
    e.compute(row, window());
    check(&e, a, 0., 0., 40., 10.);
    // A measured leaf with padding 5: the measure sees the content box (two words of 30).
    e.clear();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let t = text(
        &mut e,
        S::new().pad(5.),
        logged_words(2, 30., calls.clone()),
    );
    let row = node(&mut e, S::new().row().items(AlignItems::FlexStart), &[t]);
    e.compute(row, window());
    check(&e, t, 0., 0., 80., 30.);
    assert!(!calls.borrow().is_empty());
    assert_eq!(
        calls.borrow()[0].available_width,
        AvailableSpace::MaxContent
    );
}

#[test]
fn display_none() {
    let mut e = LayoutEngine::new();
    let a = leaf(&mut e, S::new().size(50., 20.));
    let hidden_child = leaf(&mut e, S::new().size(30., 30.));
    let hidden = node(&mut e, S::new().size(100., 100.).none(), &[hidden_child]);
    let b = leaf(&mut e, S::new().size(50., 20.));
    let column = node(&mut e, S::new().col().gap(10., 0.), &[a, hidden, b]);
    e.compute(column, window());
    check(&e, a, 0., 0., 50., 20.);
    check(&e, b, 0., 30., 50., 20.);
    check(&e, hidden, 0., 0., 0., 0.);
    check(&e, hidden_child, 0., 0., 0., 0.);
    check(&e, column, 0., 0., 50., 50.);
    // A hidden root: everything zero, also after an earlier layout.
    e.clear();
    let child = leaf(&mut e, S::new().size(30., 30.));
    let visible = node(&mut e, S::new().size(100., 100.), &[child]);
    let root = node(&mut e, S::new().none().size(200., 200.), &[visible]);
    e.compute(visible, window());
    check(&e, visible, 0., 0., 100., 100.);
    e.compute(root, window());
    check(&e, root, 0., 0., 0., 0.);
    check(&e, visible, 0., 0., 0., 0.);
    check(&e, child, 0., 0., 0., 0.);
}

#[test]
fn absolute_children() {
    // A container 300 × 200 with padding 10 and border 5: the padding box is 290 × 190 at (5, 5),
    // the content box 270 × 170 at (15, 15).
    let place = |container: S, child: S, measure: Option<MeasureFunction>| -> Rect {
        let mut e = LayoutEngine::new();
        let in_flow = leaf(&mut e, S::new().size(50., 50.));
        let abs = e.new_leaf(&child.0, measure);
        let row_start = container.0.flex_direction == FlexDirection::Row
            && container.0.justify_content == JustifyContent::FlexStart;
        let root = node(
            &mut e,
            container.size(300., 200.).pad(10.).border(5.),
            &[in_flow, abs],
        );
        e.compute(root, window());
        // The in-flow item is placed as if the absolute one were not there.
        if row_start && e.layout(in_flow).rect.origin != (Point { x: 15., y: 15. }) {
            return Rect::from_xywh(-1., -1., -1., -1.);
        }
        e.layout(abs).rect
    };
    let edges = LengthEdges::new;
    let row = || S::new().row();
    check_rect(
        place(
            row(),
            S::new()
                .size(50., 40.)
                .absolute_at(edges(px(30.), AUTO, AUTO, px(20.))),
            None,
        ),
        Rect::from_xywh(25., 35., 50., 40.),
    );
    check_rect(
        place(
            row(),
            S::new()
                .size(50., 40.)
                .absolute_at(edges(AUTO, px(20.), px(30.), AUTO)),
            None,
        ),
        Rect::from_xywh(225., 125., 50., 40.),
    );
    // Both insets set: the size between them.
    check_rect(
        place(
            row(),
            S::new().absolute_at(edges(px(0.), px(10.), px(0.), px(10.))),
            None,
        ),
        Rect::from_xywh(15., 5., 270., 190.),
    );
    // Percentages of the padding box.
    check_rect(
        place(
            row(),
            S::new()
                .wl(pct(50.))
                .hl(pct(10.))
                .absolute_at(edges(pct(50.), AUTO, AUTO, pct(10.))),
            None,
        ),
        Rect::from_xywh(34., 100., 145., 19.),
    );
    // Auto insets: the static position, by justify-content and align-items / align-self.
    check_rect(
        place(row(), S::new().size(50., 40.).absolute(), None),
        Rect::from_xywh(15., 15., 50., 40.),
    );
    check_rect(
        place(
            S::new()
                .row()
                .justify(JustifyContent::Center)
                .items(AlignItems::Center),
            S::new().size(50., 40.).absolute(),
            None,
        ),
        Rect::from_xywh(125., 80., 50., 40.),
    );
    check_rect(
        place(
            S::new().row().justify(JustifyContent::FlexEnd),
            S::new()
                .size(50., 40.)
                .absolute()
                .self_(AlignItems::FlexEnd),
            None,
        ),
        Rect::from_xywh(235., 145., 50., 40.),
    );
    check_rect(
        place(
            S::new().dir(FlexDirection::RowReverse),
            S::new().size(50., 40.).absolute(),
            None,
        ),
        Rect::from_xywh(235., 15., 50., 40.),
    );
    check_rect(
        place(
            S::new()
                .col()
                .justify(JustifyContent::Center)
                .items(AlignItems::FlexEnd),
            S::new().size(50., 40.).absolute(),
            None,
        ),
        Rect::from_xywh(235., 80., 50., 40.),
    );
    // Content-sized: two words of 40.
    check_rect(
        place(
            row(),
            S::new().absolute_at(edges(px(0.), AUTO, AUTO, px(0.))),
            Some(words(2, 40.)),
        ),
        Rect::from_xywh(5., 5., 90., 20.),
    );
    // A long text wraps at the space the insets leave (290 - 100): 190, three words a line.
    check_rect(
        place(
            row(),
            S::new().absolute_at(edges(px(0.), AUTO, AUTO, px(100.))),
            Some(words(6, 50.)),
        ),
        Rect::from_xywh(105., 5., 190., 40.),
    );
    // Auto margins between two insets centre it.
    check_rect(
        place(
            row(),
            S::new()
                .size(50., 40.)
                .margin_l(edges(px(0.), AUTO, px(0.), AUTO))
                .absolute_at(edges(px(0.), px(0.), AUTO, px(0.))),
            None,
        ),
        Rect::from_xywh(125., 5., 50., 40.),
    );
}

#[test]
fn measure_arguments() {
    // A text with padding 5 stretched in a column 200 wide: one measurement, of the content box at
    // the known width 190; the final layout needs none.
    let mut e = LayoutEngine::new();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let t = text(
        &mut e,
        S::new().pad(5.),
        logged_words(3, 50., calls.clone()),
    );
    let column = node(&mut e, S::new().col().w(200.), &[t]);
    e.compute(column, window());
    check(&e, t, 0., 0., 200., 30.);
    {
        let c = calls.borrow();
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!(e.measure_calls(), 1);
        assert_eq!(c[0].known_width, Some(190.));
        assert_eq!(c[0].known_height, None);
        assert_eq!(c[0].available_width, AvailableSpace::Definite(190.));
        assert_eq!(c[0].available_height, AvailableSpace::MaxContent);
    }
    // In a row: its max-content width first; laid out at that width it needs no second
    // measurement.
    e.clear();
    calls.borrow_mut().clear();
    let t2 = text(
        &mut e,
        S::new().pad(5.),
        logged_words(3, 50., calls.clone()),
    );
    let row = node(&mut e, S::new().row().w(300.), &[t2]);
    e.compute(row, window());
    check(&e, t2, 0., 0., 180., 30.);
    {
        let c = calls.borrow();
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!(c[0].known_width, None);
        assert_eq!(c[0].available_width, AvailableSpace::MaxContent);
        assert_eq!(c[0].available_height, AvailableSpace::MaxContent);
    }
    // compute_in() with explicit available spaces: a list measured at max-content height.
    e.clear();
    calls.borrow_mut().clear();
    let t3 = text(&mut e, S::new(), logged_words(3, 40., calls.clone()));
    let list = node(&mut e, S::new().col(), &[t3]);
    e.compute_in(
        list,
        AvailableSpace::Definite(100.),
        AvailableSpace::MaxContent,
    );
    check(&e, t3, 0., 0., 100., 40.); // fit-content of 100: two words, then one
    check(&e, list, 0., 0., 100., 40.);
    assert_eq!(calls.borrow().len(), 1, "{:?}", calls.borrow());
}

#[test]
fn content_size() {
    // A scroll container 100 × 100 with padding 10 and a child 300 high: the content is the
    // child's margin box (and a margin of 4) and the padding around it.
    let mut e = LayoutEngine::new();
    let child = leaf(&mut e, S::new().h(300.).shrink(0.).margin(0., 0., 4., 0.));
    let scroller = node(
        &mut e,
        S::new()
            .col()
            .size(100., 100.)
            .pad(10.)
            .border(1.)
            .overflow(Overflow::Scroll),
        &[child],
    );
    e.compute(scroller, window());
    check(&e, child, 11., 11., 78., 300.);
    assert_eq!(e.layout(scroller).content_size, size(98., 324.));
    assert_eq!(e.layout(child).content_size, size(78., 300.)); // a leaf: its padding box
}

#[test]
fn absolute_coordinates() {
    let mut e = LayoutEngine::new();
    let l = leaf(&mut e, S::new().size(10., 10.));
    let middle = node(&mut e, S::new().row().pad(7.).margin(0., 0., 0., 5.), &[l]);
    let root = node(
        &mut e,
        S::new()
            .row()
            .size(200., 200.)
            .pad(10.)
            .items(AlignItems::FlexStart),
        &[middle],
    );
    e.compute(root, window());
    check(&e, middle, 15., 10., 24., 24.);
    assert_eq!(e.absolute(l), Rect::from_xywh(22., 17., 10., 10.));
    assert_eq!(e.absolute(root), Rect::from_xywh(0., 0., 200., 200.));
}

#[test]
fn malformed_input() {
    let (nan, inf) = (f32::NAN, f32::INFINITY);
    let mut e = LayoutEngine::new();
    let mut all = Vec::new();
    // Negative sizes (auto), padding and gaps (0); NaN and infinite values; max below min.
    let negative = leaf(&mut e, S::new().w(-50.).h(-1.).pad(-5.).border(-2.));
    let min_wins = leaf(
        &mut e,
        S::new().w(10.).h(10.).min_w(px(100.)).max_w(px(50.)),
    );
    all.extend([negative, min_wins]);
    all.push(leaf(
        &mut e,
        S::new()
            .w(nan)
            .h(nan)
            .grow(nan)
            .shrink(nan)
            .basis(nan)
            .margin(nan, nan, nan, nan),
    ));
    all.push(leaf(
        &mut e,
        S::new().w(inf).h(20.).min_h(px(inf)).basis(inf),
    ));
    all.push(leaf(
        &mut e,
        S::new()
            .wl(pct(1e30))
            .hl(pct(-1e30))
            .margin_l(LengthEdges::new(pct(1e30), pct(-1e30), pct(nan), pct(inf))),
    ));
    all.push(leaf(&mut e, S::new().w(10.).ratio(nan)));
    all.push(leaf(&mut e, S::new().w(10.).ratio(0.)));
    all.push(leaf(&mut e, S::new().w(10.).ratio(1e-30)));
    all.push(text(
        &mut e,
        S::new(),
        Box::new(|_, _, _, _| size(f32::NAN, -f32::INFINITY)),
    ));
    all.push(text(
        &mut e,
        S::new(),
        Box::new(|_, _, _, _| size(f32::INFINITY, 1e38)),
    ));
    all.push(leaf(
        &mut e,
        S::new().absolute_at(LengthEdges::new(px(nan), px(inf), pct(nan), px(-inf))),
    ));
    let children = all.clone();
    let row = node(
        &mut e,
        S::new().row().wrap().gap(-10., nan).pad(nan).w(nan),
        &children,
    );
    all.push(row);
    e.compute_in(
        row,
        AvailableSpace::Definite(nan),
        AvailableSpace::Definite(-inf),
    );
    for &id in &all {
        assert!(
            finite_rect(e.layout(id).rect),
            "node {id}: {:?}",
            e.layout(id).rect
        );
    }
    assert_eq!(e.layout(min_wins).rect.width(), 100.);
    assert_eq!(e.layout(negative).rect.width(), 0.);
    e.compute_in(
        row,
        AvailableSpace::Definite(inf),
        AvailableSpace::MinContent,
    );
    for &id in &all {
        assert!(finite_rect(e.layout(id).rect), "node {id}");
    }
    e.compute(row, size(-100., nan));
    for &id in &all {
        assert!(finite_rect(e.layout(id).rect), "node {id}");
    }
    // Huge flex factors keep their proportions; infinite ones count as the largest float.
    e.clear();
    let a = leaf(&mut e, S::new().basis(0.).grow(1e30).h(10.));
    let b = leaf(&mut e, S::new().basis(0.).grow(3e30).h(10.));
    let r = node(&mut e, S::new().row().size(400., 10.), &[a, b]);
    e.compute(r, window());
    check(&e, a, 0., 0., 100., 10.);
    check(&e, b, 100., 0., 300., 10.);
    e.clear();
    let a = leaf(&mut e, S::new().basis(0.).grow(inf).h(10.));
    let b = leaf(&mut e, S::new().basis(0.).grow(f32::MAX).h(10.));
    let c = leaf(&mut e, S::new().basis(300.).shrink(inf).h(10.));
    let d = leaf(&mut e, S::new().basis(300.).shrink(f32::MAX).h(10.));
    let r = node(&mut e, S::new().row().size(400., 10.), &[a, b]);
    let r2 = node(&mut e, S::new().row().size(400., 10.), &[c, d]);
    let both = node(&mut e, S::new().col().size(400., 20.), &[r, r2]);
    e.compute(both, window());
    check(&e, a, 0., 0., 200., 10.);
    check(&e, b, 200., 0., 200., 10.);
    check(&e, c, 0., 0., 200., 10.);
    check(&e, d, 200., 0., 200., 10.);
}

#[test]
fn cache_per_compute() {
    // Every compute() starts afresh: the same measurements again, counted for that compute only.
    let mut e = LayoutEngine::new();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let icon = leaf(&mut e, S::new().size(24., 24.).shrink(0.));
    let t = text(
        &mut e,
        S::new().grow(1.),
        logged_words(10, 40., calls.clone()),
    );
    let row = node(&mut e, S::new().row().w(300.), &[icon, t]);
    e.compute(row, window());
    let first = e.measure_calls();
    assert_eq!(calls.borrow().len(), first);
    e.compute(row, window());
    assert_eq!(e.measure_calls(), first);
    assert_eq!(calls.borrow().len(), 2 * first);
    assert!(first <= 3, "{first}");
    check(&e, t, 24., 0., 276., 40.);
}

#[test]
fn clear_and_rebuild() {
    let mut e = LayoutEngine::new();
    for frame in 0..3 {
        e.clear();
        assert_eq!(e.node_count(), 0);
        let a = leaf(&mut e, S::new().size(10. + frame as f32, 10.));
        let b = leaf(&mut e, S::new().grow(1.).h(10.));
        let row = node(&mut e, S::new().row().w(100.), &[a, b]);
        assert_eq!(a, 0);
        assert_eq!(row, 2);
        e.compute(row, window());
        check(&e, b, 10. + frame as f32, 0., 90. - frame as f32, 10.);
        assert_eq!(e.style(a).width, px(10. + frame as f32));
    }
}
