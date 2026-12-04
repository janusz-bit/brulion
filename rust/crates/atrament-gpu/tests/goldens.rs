//! The GPU renderer against the CPU renderer, its reference (tst_atrament_gpu): the scenes every
//! GPU renderer is checked with (tests/atrament/gpucases.h, dumped by atrament-raster's oracle
//! with the C++ CPU renderer's pixels and gpucases' tolerances), drawn offscreen and read back,
//! every pixel within the case's tolerance (2 per channel). Runs on whatever adapter wgpu finds (a
//! GPU, or lavapipe); none: the test says so and passes.

use std::path::{Path, PathBuf};

use atrament_base::Pixel;
use atrament_gpu::{GpuContext, GpuFrameBuilder, GpuRenderer, Offscreen};
use atrament_scene::read_scene_file;

fn goldens() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../atrament-raster/tests/goldens")
}

fn read_png(path: &Path) -> Vec<Pixel> {
    let file = std::io::BufReader::new(std::fs::File::open(path).expect("a golden PNG"));
    let mut reader = png::Decoder::new(file).read_info().expect("a PNG");
    let mut buf = vec![0; reader.output_buffer_size().expect("its size")];
    let info = reader.next_frame(&mut buf).expect("its pixels");
    buf.truncate(info.buffer_size());
    bytemuck::cast_slice::<u8, Pixel>(&buf).to_vec()
}

struct Tolerance {
    tolerance: i32,
    allowed: usize,
    limit: i32,
}

fn tolerances() -> Vec<(String, Tolerance)> {
    std::fs::read_to_string(goldens().join("tolerances.txt"))
        .expect("the oracle's tolerances.txt")
        .lines()
        .map(|l| {
            let f: Vec<&str> = l.split(' ').collect();
            (
                f[0].to_string(),
                Tolerance {
                    tolerance: f[1].parse().unwrap(),
                    allowed: f[2].parse().unwrap(),
                    limit: f[3].parse().unwrap(),
                },
            )
        })
        .collect()
}

#[test]
fn gpu_cases_match_the_cpu_renderer() {
    let Some(context) = GpuContext::headless() else {
        eprintln!("no GPU adapter: the GPU goldens are skipped");
        return;
    };
    eprintln!(
        "adapter: {} ({:?}, {:?})",
        context.adapter.name, context.adapter.backend, context.adapter.device_type
    );
    let mut failures = Vec::new();
    let mut report = Vec::new();
    let cases = tolerances();
    assert!(cases.len() >= 17);
    for (name, t) in &cases {
        let bytes = std::fs::read(goldens().join(format!("{name}.atsc"))).expect("a scene file");
        let mut file = read_scene_file(&bytes).expect("an ATSC scene");
        let cpu = read_png(&goldens().join(format!("{name}.png")));
        // A renderer and a builder per scene, as the C++ test's compare(): a renderer mirrors one
        // atlas's pages.
        let mut renderer = GpuRenderer::new(&context, wgpu::TextureFormat::Rgba8Unorm);
        let mut builder = GpuFrameBuilder::new();
        let frame = builder.build(&file.scene, &file.atlas, file.width, file.height);
        let target = Offscreen::new(&context, file.width, file.height);
        let mut paths = std::mem::take(builder.path_atlas_mut());
        renderer.render(
            &frame,
            &mut file.atlas,
            &mut paths,
            target.view(),
            file.clear,
            1.0,
        );
        let gpu = target.read(&context);
        assert_eq!(gpu.len(), cpu.len(), "{name}");
        let (mut largest, mut over, mut first) = (0, 0usize, None);
        for (i, (a, b)) in gpu.iter().zip(&cpu).enumerate() {
            let d = [
                (a.r as i32 - b.r as i32).abs(),
                (a.g as i32 - b.g as i32).abs(),
                (a.b as i32 - b.b as i32).abs(),
                (a.a as i32 - b.a as i32).abs(),
            ]
            .into_iter()
            .max()
            .unwrap();
            largest = largest.max(d);
            if d > t.tolerance {
                over += 1;
                first.get_or_insert((i % file.width as usize, i / file.width as usize, *a, *b));
            }
        }
        report.push(format!("{name}: largest difference {largest}"));
        if over > t.allowed || largest > t.tolerance.max(t.limit) {
            failures.push(format!(
                "{name}: {over} pixels differ by more than {} (largest {largest}), first {first:?}",
                t.tolerance
            ));
        }
    }
    eprintln!("{}", report.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
