use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::DeflateEncoder;

/// Built-in extension sources and data files compressed with raw DEFLATE at build time so every
/// binary (especially multi-ABI Android builds and WASM) embeds ~0.48 MiB instead of ~2.05 MiB.
const ASSETS: &[(&str, &str)] = &[
    ("builtin/silownia.luau", "silownia.luau.deflate"),
    ("builtin/asystent.luau", "asystent.luau.deflate"),
    ("builtin/nawyki.luau", "nawyki.luau.deflate"),
    ("builtin/fiszki.luau", "fiszki.luau.deflate"),
    ("builtin/exercises.json", "exercises.json.deflate"),
    (
        "builtin/exercise-instructions.json",
        "exercise-instructions.json.deflate",
    ),
    (
        "builtin/exercise-instructions-pl.json",
        "exercise-instructions-pl.json.deflate",
    ),
    ("../../../docs/EXTENSIONS.md", "EXTENSIONS.md.deflate"),
];

fn compress_asset(manifest_dir: &Path, out_dir: &Path, rel_src: &str, out_name: &str) {
    let src_path = manifest_dir.join(rel_src);
    println!("cargo:rerun-if-changed={}", src_path.display());

    let raw = fs::read(&src_path).unwrap_or_else(|e| {
        panic!(
            "failed to read built-in extension asset {}: {e}",
            src_path.display()
        )
    });

    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder
        .write_all(&raw)
        .expect("raw deflate compression failed");
    let compressed = encoder.finish().expect("raw deflate finish failed");

    let dst_path = out_dir.join(out_name);
    fs::write(&dst_path, compressed).unwrap_or_else(|e| {
        panic!(
            "failed to write compressed asset {}: {e}",
            dst_path.display()
        )
    });
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));

    for &(rel_src, out_name) in ASSETS {
        compress_asset(&manifest_dir, &out_dir, rel_src, out_name);
    }
}
