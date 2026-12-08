use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::DeflateEncoder;

/// Built-in WASM plugins compressed with raw DEFLATE at build time so every binary
/// (desktop, Android, CLI, and browser WASM) stays compact and inflates plugins lazily on demand.
const BUILTINS: &[(&str, &str)] = &[
    ("builtin/nawyki.wasm", "nawyki.wasm.deflate"),
    ("builtin/silownia.wasm", "silownia.wasm.deflate"),
    ("builtin/fiszki.wasm", "fiszki.wasm.deflate"),
    ("builtin/asystent.wasm", "asystent.wasm.deflate"),
];

fn compress_optional_wasm(manifest_dir: &Path, out_dir: &Path, rel_src: &str, out_name: &str) {
    let src_path = manifest_dir.join(rel_src);
    println!("cargo:rerun-if-changed={}", src_path.display());

    let raw = fs::read(&src_path).unwrap_or_default();

    let compressed = if raw.is_empty() {
        Vec::new()
    } else {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
        encoder
            .write_all(&raw)
            .expect("raw deflate compression failed");
        encoder.finish().expect("raw deflate finish failed")
    };

    let dst_path = out_dir.join(out_name);
    fs::write(&dst_path, compressed).unwrap_or_else(|e| {
        panic!(
            "failed to write compressed builtin WASM {}: {e}",
            dst_path.display()
        )
    });
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=builtin");
    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));

    for &(rel_src, out_name) in BUILTINS {
        compress_optional_wasm(&manifest_dir, &out_dir, rel_src, out_name);
    }
}
