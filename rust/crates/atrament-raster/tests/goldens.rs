//! The golden harness: every scene the C++ oracle wrote (`oracle/run.sh` → `tests/goldens/*.atsc`,
//! the scenes of `tests/atrament/gpucases.h`, whole and within a damage rectangle), drawn by the
//! Rust renderer and compared with the C++ CPU renderer's pixels (`*.png`, premultiplied bytes as
//! they are) within 2 levels per channel — the tolerance of the C++ goldens (docs/ATRAMENT.md
//! "Testing"). The port keeps the C++'s arithmetic, so every pixel is expected to be the same:
//! the test reports any difference, and fails beyond the tolerance.

use std::path::{Path, PathBuf};

use atrament_base::Pixel;
use atrament_raster::{RasterRenderer, RasterTarget};
use atrament_scene::read_scene_file;

fn goldens() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/goldens")
}

/// The PNG's bytes as they are (the oracle stores premultiplied bytes in an RGBA PNG).
fn read_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = std::io::BufReader::new(std::fs::File::open(path).expect("a golden PNG"));
    let mut reader = png::Decoder::new(file).read_info().expect("a PNG");
    let mut buf = vec![0; reader.output_buffer_size().expect("its size")];
    let info = reader.next_frame(&mut buf).expect("its pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba, "{}", path.display());
    assert_eq!(info.bit_depth, png::BitDepth::Eight, "{}", path.display());
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

/// What the C++ drew over before a damaged frame (oracle/dump.cpp): a pattern, so the clip shows.
fn prefilled(t: &mut RasterTarget) {
    for (i, p) in t.pixels.iter_mut().enumerate() {
        *p = Pixel::new(
            (i.wrapping_mul(7)) as u8,
            (i.wrapping_mul(13)) as u8,
            (i.wrapping_mul(29)) as u8,
            255,
        );
    }
}

struct Outcome {
    name: String,
    largest: i32,
    differing: usize,
}

fn render_and_compare(scene_path: &Path) -> Outcome {
    let name = scene_path
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let bytes = std::fs::read(scene_path).expect("a scene file");
    let file = read_scene_file(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut target = RasterTarget::new(file.width, file.height);
    if file.damage.is_some() {
        prefilled(&mut target);
    }
    RasterRenderer::new().render_target(
        &file.scene,
        &file.atlas,
        &mut target,
        file.clear,
        file.damage,
    );
    let (w, h, want) = read_png(&scene_path.with_extension("png"));
    assert_eq!((w as i32, h as i32), (file.width, file.height), "{name}");
    let got: &[u8] = bytemuck::cast_slice(&target.pixels);
    let mut largest = 0;
    let mut differing = 0;
    for (a, b) in got.as_chunks::<4>().0.iter().zip(want.as_chunks::<4>().0) {
        let d = a
            .iter()
            .zip(b)
            .map(|(x, y)| (*x as i32 - *y as i32).abs())
            .max()
            .unwrap_or(0);
        largest = largest.max(d);
        differing += usize::from(d > 0);
    }
    if largest > 2 {
        let out = std::env::temp_dir().join(format!("atrament-rs-{name}.png"));
        let file = std::io::BufWriter::new(std::fs::File::create(&out).unwrap());
        let mut enc = png::Encoder::new(file, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(got).unwrap();
        eprintln!("{name}: the Rust frame is {}", out.display());
    }
    Outcome {
        name,
        largest,
        differing,
    }
}

#[test]
fn cpu_renderer_matches_the_cpp_goldens() {
    let mut scenes: Vec<PathBuf> = std::fs::read_dir(goldens())
        .expect("tests/goldens")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "atsc"))
        .collect();
    scenes.sort();
    assert!(scenes.len() >= 30, "{} scenes", scenes.len());
    let outcomes: Vec<Outcome> = scenes.iter().map(|p| render_and_compare(p)).collect();
    let mut failures = Vec::new();
    for o in &outcomes {
        if o.differing > 0 {
            eprintln!(
                "{}: {} pixels differ, by {} at most",
                o.name, o.differing, o.largest
            );
        }
        if o.largest > 2 {
            failures.push(o.name.clone());
        }
    }
    let exact = outcomes.iter().filter(|o| o.differing == 0).count();
    eprintln!(
        "{exact} of {} scenes exactly the C++ renderer's pixels",
        outcomes.len()
    );
    assert!(failures.is_empty(), "beyond 2 levels: {failures:?}");
}
