#![cfg_attr(target_family = "wasm", no_main)]
//! Brulion's page in GPUI (docs/GPUI-EVALUATION.md): bench_atrament_page's 1 000 blocks as rich
//! text rows in a `list`, one of them edited through GPUI's text input, at 1280 × 800 — drawn
//! as Atrament's PageView draws them (tests/bench/bench_atrament_window --screenshot).
//!
//!   brulion-gpui-page [FILE.md]              the page (default: the generator's 1 000 blocks)
//!   BRULION_BENCH=FILE.jsonl brulion-gpui-page   the scenario of bench_atrament_window, its JSON lines
//!   BRULION_ROW=n            the page scrolled to block n (screenshots)
//!   BRULION_EDIT_ROW=n       block n edited
//!   BRULION_SAMPLE=text      the typography sample (Atrament's gallery's) instead of the page

mod bench;
mod input;
mod page;
mod sample;
mod view;

use gpui::{App, AppContext, Bounds, WindowBounds, WindowOptions, px, size};
use gpui_platform::application;

#[cfg(not(target_family = "wasm"))]
fn main() {
    run(std::env::args().nth(1), std::env::var("BRULION_BENCH").ok());
}

/// The browser: the generated page; `?bench` runs the scenario (JSON lines on the console).
#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    gpui_platform::web_init();
    let search = web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default();
    run(None, search.contains("bench").then(|| "console".to_string()));
}

fn run(path: Option<String>, bench: Option<String>) {
    let _ = bench::MAIN_STARTED.set(web_time::Instant::now());
    let markdown = match path {
        Some(path) => std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}")),
        None => page::generate(1000),
    };
    #[cfg(feature = "brulion-core")]
    let blocks = page::parse_with_core(&markdown);
    #[cfg(not(feature = "brulion-core"))]
    let blocks = page::parse(&markdown);
    application().run(move |cx: &mut App| {
        let sample = cfg!(not(target_family = "wasm")) && std::env::var("BRULION_SAMPLE").as_deref() == Ok("text");
        view::load_fonts(cx, sample);
        input::bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        // No frame-rate caps: GPUI's defaults draw an inactive window, or any window in a power
        // saving mode, at most every 33 ms — the compositor's rate here, as Atrament's.
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            inactive_frame_interval: None,
            low_power_frame_interval: None,
            ..Default::default()
        };
        // BRULION_GPUI_DEFAULT_PACING=1: GPUI's own caps kept (docs/GPUI-EVALUATION.md, "Pacing").
        let options = if std::env::var_os("BRULION_GPUI_DEFAULT_PACING").is_some() {
            WindowOptions { inactive_frame_interval: WindowOptions::default().inactive_frame_interval, low_power_frame_interval: WindowOptions::default().low_power_frame_interval, ..options }
        } else {
            options
        };
        if sample {
            cx.open_window(options, |_, cx| cx.new(|_| sample::Sample)).unwrap();
            return;
        }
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
