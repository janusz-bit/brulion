//! The gallery drawn by atrament-rs against the C++ gallery's own frames (`tests/goldens/
//! gallery-<section>.png`: `atrament-gallery --screenshot … --size 1280x800 --section N`, the CPU
//! renderer): every pixel within 2 levels per channel but the footer's statistics, which change
//! with every frame. ATRAMENT_GALLERY_DIFF=<dir> writes each frame and its differences there.

use std::path::Path;

use atrament_base::Size;
use atrament_ui::gallery::{Gallery, gallery_fonts};
use atrament_ui::testplatform::TestPlatform;
use atrament_ui::*;

fn read_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::BufReader::new(
        std::fs::File::open(path).expect("the golden"),
    ));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut buf = vec![0; reader.output_buffer_size().expect("its size")];
    let info = reader.next_frame(&mut buf).expect("its pixels");
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .chunks(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        other => panic!("{other:?}"),
    };
    (info.width, info.height, rgba)
}

/// The largest difference per channel over the frame but its last `footer` rows, and how many
/// pixels differ by more than 2.
fn compare(section: usize) -> (i32, usize) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let (w, h, golden) = read_png(&dir.join(format!("tests/goldens/gallery-{section}.png")));
    let fonts = gallery_fonts(&dir.join("../../../assets/fonts"));
    let platform = TestPlatform::new();
    let mut app = App::new(platform.clone(), fonts);
    let gallery = app.new_entity(Gallery::new);
    gallery.update(&mut app, |g, _| g.section = section);
    let tw = platform.open_window(
        &mut app,
        Size {
            width: w as f32,
            height: h as f32,
        },
        1.0,
        gallery.view(),
    );
    let img = tw.image();
    let footer = 31;
    let mut largest = 0;
    let mut over = 0;
    let mut diff = Vec::new();
    for y in 0..h as i32 - footer {
        for x in 0..w as i32 {
            let p = img.at(x, y);
            let i = ((y as u32 * w + x as u32) * 4) as usize;
            let d = [p.r, p.g, p.b]
                .iter()
                .zip(&golden[i..i + 3])
                .map(|(&a, &b)| (a as i32 - b as i32).abs())
                .max()
                .unwrap_or(0);
            largest = largest.max(d);
            if d > 2 {
                over += 1;
            }
            diff.push(d);
        }
    }
    if let Some(out) = std::env::var_os("ATRAMENT_GALLERY_DIFF") {
        let out = Path::new(&out);
        let bytes: Vec<u8> = diff
            .iter()
            .flat_map(|&d| [(d * 40).min(255) as u8, 0, 0, 255])
            .collect();
        let file = std::fs::File::create(out.join(format!("diff-{section}.png"))).unwrap();
        let mut e = png::Encoder::new(std::io::BufWriter::new(file), w, h - footer as u32);
        e.set_color(png::ColorType::Rgba);
        e.write_header().unwrap().write_image_data(&bytes).unwrap();
    }
    (largest, over)
}

#[test]
fn the_cpp_gallerys_frames() {
    for section in 0..4 {
        let (largest, over) = compare(section);
        eprintln!("section {section}: largest difference {largest}, {over} pixels over 2");
        assert!(
            largest <= 2,
            "section {section}: largest difference {largest}, {over} pixels over 2"
        );
    }
}
