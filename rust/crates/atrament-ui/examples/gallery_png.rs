//! The gallery drawn by the CPU renderer on the test platform into a PNG — the C++
//! `atrament-gallery --screenshot`'s counterpart, for comparing the two:
//! `cargo run -p atrament-ui --example gallery_png -- out.png [--size 1280x800] [--scale 1]
//! [--section 0-3] [--accessibility]`.

use std::path::Path;

use atrament_base::Size;
use atrament_ui::gallery::{Gallery, THEME, gallery_fonts};
use atrament_ui::testplatform::TestPlatform;
use atrament_ui::*;

fn arg<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args
        .get(1)
        .filter(|a| !a.starts_with("--"))
        .cloned()
        .unwrap_or("gallery.png".into());
    let (w, h) = arg(&args, "--size")
        .and_then(|s| s.split_once('x'))
        .map_or((1280.0, 800.0), |(a, b)| {
            (a.parse().unwrap_or(1280.0), b.parse().unwrap_or(800.0))
        });
    let scale: f32 = arg(&args, "--scale")
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.0);
    let section: usize = arg(&args, "--section")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let fonts = gallery_fonts(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts"));
    let platform = TestPlatform::new();
    let mut app = App::new(platform.clone(), fonts);
    let gallery = app.new_entity(Gallery::new);
    gallery.update(&mut app, |g, _| g.section = section);
    let tw = platform.open_window(
        &mut app,
        Size {
            width: w,
            height: h,
        },
        scale,
        gallery.view(),
    );
    if args.iter().any(|a| a == "--accessibility") {
        app.update_window(tw.id, |w, _| w.set_accessibility_enabled(true));
        tw.settle(&mut app);
        print!("{}", app.window(tw.id).unwrap().accessibility_tree().dump());
    }
    let _ = THEME;
    let img = tw.image();
    let file = std::io::BufWriter::new(std::fs::File::create(&out).expect("the output file"));
    let mut encoder = png::Encoder::new(file, img.width as u32, img.height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let bytes: Vec<u8> = img
        .pixels
        .iter()
        .flat_map(|p| {
            // Premultiplied to straight (the frame is opaque: the same bytes).
            let a = p.a as u32;
            let un = |c: u8| {
                (c as u32 * 255 + a / 2)
                    .checked_div(a)
                    .map_or(0, |v| v.min(255) as u8)
            };
            [un(p.r), un(p.g), un(p.b), p.a]
        })
        .collect();
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(&bytes))
        .expect("a PNG");
    eprintln!("{out}: {}×{} section {section}", img.width, img.height);
}
