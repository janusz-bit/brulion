//! The time of tst_atrament_raster's synthetic UI frame (1280 × 800, 2 000 quads, 5 000 glyphs,
//! 5 shadows) drawn by the Rust CPU renderer, measured as the C++ test measures it: the fastest of
//! 15 frames and the mean of 30. `cargo run --release -p atrament-raster --example uiframe`;
//! the C++ figure comes from `oracle/run.sh` (-O2, the same machine).

#[path = "../tests/support/uiframe.rs"]
mod uiframe;

use std::time::Instant;

use atrament_base::WHITE;
use atrament_raster::{RasterRenderer, RasterTarget};

fn main() {
    let (scene, atlas) = uiframe::ui_frame();
    let mut target = RasterTarget::new(uiframe::WIDTH, uiframe::HEIGHT);
    let mut renderer = RasterRenderer::new();
    let stats = renderer.render_target(&scene, &atlas, &mut target, WHITE, None);
    // ATRAMENT_UIFRAME_FRAMES=n: n more frames and nothing else, for perf stat's counts (as the
    // C++ oracle takes it).
    if let Some(frames) = std::env::var("ATRAMENT_UIFRAME_FRAMES")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&n| n > 0)
    {
        for _ in 0..frames {
            renderer.render_target(&scene, &atlas, &mut target, WHITE, None);
        }
        return;
    }
    let mut fastest = f64::MAX;
    for _ in 0..15 {
        let t0 = Instant::now();
        renderer.render_target(&scene, &atlas, &mut target, WHITE, None);
        fastest = fastest.min(t0.elapsed().as_secs_f64() * 1e3);
    }
    let t0 = Instant::now();
    for _ in 0..30 {
        renderer.render_target(&scene, &atlas, &mut target, WHITE, None);
    }
    let mean = t0.elapsed().as_secs_f64() * 1e3 / 30.0;
    println!(
        "Rust uiframe {}x{}: {} primitives ({} drawn), {} pixels evaluated: {fastest:.3} ms (fastest of 15), {mean:.3} ms (mean of 30)",
        uiframe::WIDTH,
        uiframe::HEIGHT,
        scene.len(),
        stats.primitives,
        stats.pixels_touched
    );
}
