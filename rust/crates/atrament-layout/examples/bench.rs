//! tst_atrament_layout's tenThousandNodes as a benchmark: a list of 2500 rows, each an icon, a
//! text that takes the rest and a trailing mark (10 001 nodes, one measured leaf a row); the
//! compute alone and the frame (build + compute), the fastest of 10 each — as `oracle/bench.cpp`
//! times the C++ engine. `cargo run --release -p atrament-layout --example bench`.

use std::time::Instant;

use atrament_base::{Edges, Size, size};
use atrament_layout::*;

fn paragraph(words: Vec<f32>) -> MeasureFunction {
    Box::new(move |kw, kh, aw, _ah| {
        let (space, line_height) = (10.0f32, 20.0f32);
        let mut min_content = 0.0f32;
        let mut max_content = 0.0f32;
        for &w in &words {
            min_content = min_content.max(w);
            max_content += if max_content > 0.0 { space } else { 0.0 } + w;
        }
        let width = match (kw, aw) {
            (Some(k), _) => k,
            (None, AvailableSpace::Definite(a)) => max_content.min(min_content.max(a)),
            (None, AvailableSpace::MinContent) => min_content,
            (None, AvailableSpace::MaxContent) => max_content,
        };
        let mut line = -1.0f32;
        let mut lines = 0;
        for &w in &words {
            if line >= 0.0 && line + space + w <= width + 1e-3 {
                line += space + w;
            } else {
                line = w;
                lines += 1;
            }
        }
        size(width, kh.unwrap_or(lines as f32 * line_height))
    })
}

fn fixed(w: f32, h: f32) -> LayoutStyle {
    LayoutStyle {
        width: Length::Px(w),
        height: Length::Px(h),
        flex_shrink: 0.0,
        ..Default::default()
    }
}

fn build(e: &mut LayoutEngine, rows: &mut Vec<NodeId>) -> NodeId {
    e.clear();
    rows.clear();
    let row = LayoutStyle {
        flex_direction: FlexDirection::Row,
        padding: Edges::all(8.0),
        column_gap: 8.0,
        align_items: AlignItems::Center,
        ..Default::default()
    };
    let grow = LayoutStyle {
        flex_grow: 1.0,
        ..Default::default()
    };
    for i in 0..2500 {
        let icon = e.new_leaf(&fixed(24.0, 24.0), None);
        let label = e.new_leaf(
            &grow,
            Some(paragraph(vec![40.0, 55.0, 30.0, (20 + i % 50) as f32])),
        );
        let trailing = e.new_leaf(&fixed(16.0, 16.0), None);
        rows.push(e.new_node(&row, &[icon, label, trailing]));
    }
    let col = LayoutStyle {
        flex_direction: FlexDirection::Column,
        width: Length::Px(800.0),
        ..Default::default()
    };
    e.new_node(&col, rows)
}

fn fastest_ms(runs: usize, mut f: impl FnMut()) -> f64 {
    (0..runs)
        .map(|_| {
            let t0 = Instant::now();
            f();
            t0.elapsed().as_secs_f64() * 1e3
        })
        .fold(f64::MAX, f64::min)
}

fn main() {
    let mut e = LayoutEngine::new();
    let mut rows = Vec::new();
    let mut root = build(&mut e, &mut rows);
    let window: Size = size(800.0, 600.0);
    e.compute(root, window);
    let last = e.layout(*rows.last().expect("rows")).rect;
    // `build` or `compute` and a count: that part alone, for perf stat's counts.
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 {
        let n: usize = args[2].parse().expect("a count");
        for _ in 0..n {
            if args[1].starts_with('b') {
                root = build(&mut e, &mut rows);
            } else {
                e.compute(root, window);
            }
        }
        std::hint::black_box(e.layout(root));
        return;
    }
    let compute = fastest_ms(10, || e.compute(root, window));
    let build_only = fastest_ms(10, || {
        root = build(&mut e, &mut rows);
    });
    let frame = fastest_ms(10, || {
        root = build(&mut e, &mut rows);
        e.compute(root, window);
    });
    println!(
        "Rust 10 001 nodes: compute {compute:.3} ms, build + compute {frame:.3} ms (build {build_only:.3} ms), {} measure calls; last row at {}, {} {} x {}",
        e.measure_calls(),
        last.left(),
        last.top(),
        last.width(),
        last.height()
    );
}
