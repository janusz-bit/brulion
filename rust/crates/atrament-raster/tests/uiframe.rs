//! tst_atrament_raster's synthetic UI frame (1280 × 800, 7 013 primitives) built in Rust the same
//! way and drawn: its pixels are the C++ renderer's (their FNV-1a, printed by oracle/run.sh), and
//! what lies under the popup and the cards is not drawn (occlusion).

#[path = "support/uiframe.rs"]
mod uiframe;

use atrament_base::{HASH_SEED, WHITE, hash_bytes};
use atrament_raster::{RasterRenderer, RasterTarget};

#[test]
fn ui_frame_is_the_cpp_frame() {
    let (scene, atlas) = uiframe::ui_frame();
    assert_eq!(scene.len(), 7013);
    let mut target = RasterTarget::new(uiframe::WIDTH, uiframe::HEIGHT);
    let stats = RasterRenderer::new().render_target(&scene, &atlas, &mut target, WHITE, None);
    // The C++'s numbers for the same frame: 6 124 drawn, 3 508 175 pixels evaluated.
    assert_eq!(stats.primitives, 6124);
    assert_eq!(stats.pixels_touched, 3_508_175);
    let hash = hash_bytes(bytemuck::cast_slice(&target.pixels), HASH_SEED);
    assert_eq!(hash, uiframe::CPP_PIXELS_FNV, "{hash:016x}");
}
