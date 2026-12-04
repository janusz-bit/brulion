//! The gallery drawn by the CPU renderer into a PNG (premultiplied bytes made straight):
//! `cargo run -p atrament-ui --example gallery_png -- out.png [scale]`.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use atrament_base::{Size, rgb};
use atrament_raster::{RasterRenderer, RasterTarget};
use atrament_text::FontCollection;
use atrament_ui::Window;
use atrament_ui::gallery::{GalleryState, gallery};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).map_or("gallery.png", String::as_str);
    let scale: f32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(2.0);
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts");
    let mut fonts = FontCollection::new();
    for f in [
        "ui/BrulionInter-Regular.ttf",
        "ui/BrulionInter-Bold.ttf",
        "BrulionEmoji.ttf",
        "BrulionMath.otf",
    ] {
        fonts.add_font_file(dir.join(f));
    }
    fonts.set_fallback_families(&["Brulion Emoji", "Brulion Math"]);
    let mut window = Window::new(
        fonts,
        Size {
            width: 480.0,
            height: 420.0,
        },
        scale,
    );
    let state = Rc::new(RefCell::new(GalleryState::default()));
    window.draw(gallery(&state));
    let (w, h) = window.device_size();
    let mut target = RasterTarget::new(w, h);
    RasterRenderer::new().render_target(
        window.scene(),
        window.atlas(),
        &mut target,
        rgb(0xffffff),
        None,
    );
    let file = std::io::BufWriter::new(std::fs::File::create(out).expect("the output file"));
    let mut encoder = png::Encoder::new(file, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let bytes: Vec<u8> = target
        .pixels
        .iter()
        .flat_map(|p| {
            let un = |c: u8| {
                if p.a == 0 {
                    0
                } else {
                    ((c as u32 * 255 + p.a as u32 / 2) / p.a as u32).min(255) as u8
                }
            };
            [un(p.r), un(p.g), un(p.b), p.a]
        })
        .collect();
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&bytes)
        .unwrap();
    println!("{out}: {w}×{h}, {} primitives", window.scene().len());
}
