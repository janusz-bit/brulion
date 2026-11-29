//! Brulion's page in GPUI (docs/GPUI-EVALUATION.md): bench_atrament_page's 1 000 blocks as rich
//! text rows in a `list`, one of them edited through GPUI's text input, at 1280 × 800 — drawn
//! as Atrament's PageView draws them (tests/bench/bench_atrament_window --screenshot).
//!
//!   brulion-gpui-page [FILE.md]              the page (default: the generator's 1 000 blocks)
//!   BRULION_BENCH=FILE.jsonl brulion-gpui-page   the scenario of bench_atrament_window, its JSON lines
//!   BRULION_ROW=n            the page scrolled to block n (screenshots)
//!   BRULION_EDIT_ROW=n       block n edited

mod bench;
mod input;
mod page;
mod view;

use gpui::{App, AppContext, Bounds, WindowBounds, WindowOptions, px, size};
use gpui_platform::application;

fn main() {
    let _ = bench::MAIN_STARTED.set(std::time::Instant::now());
    let markdown = match std::env::args().nth(1) {
        Some(path) => std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}")),
        None => page::generate(1000),
    };
    let bench = std::env::var("BRULION_BENCH").ok();
    #[cfg(feature = "brulion-core")]
    let blocks = page::parse_with_core(&markdown);
    #[cfg(not(feature = "brulion-core"))]
    let blocks = page::parse(&markdown);
    application().run(move |cx: &mut App| {
        view::load_fonts(cx);
        input::bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        match bench {
            Some(out) => bench::open(cx, options, blocks, out),
            None => {
                cx.open_window(options, |window, cx| {
                    cx.new(|cx| {
                        let mut v = view::PageView::new(blocks, cx);
                        if let Some(row) = env_row("BRULION_ROW") {
                            v.list.scroll_to(gpui::ListOffset { item_ix: row, offset_in_item: px(0.) });
                        }
                        if let Some(row) = env_row("BRULION_EDIT_ROW") {
                            v.start_editing(row, window, cx);
                        }
                        v
                    })
                })
                .unwrap();
            }
        }
    });
}

fn env_row(name: &str) -> Option<usize> {
    std::env::var(name).ok()?.parse().ok()
}
