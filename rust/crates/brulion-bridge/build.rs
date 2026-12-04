//! Writes the C++ half of every `#[cxx::bridge]` in src/*.rs (cxx-gen) — a header and a source per
//! bridge — and cxx's own `rust/cxx.h`, into `$BRULION_CXXBRIDGE_DIR` when CMake sets it
//! (cmake/BrulionRust.cmake):
//!
//!   include/rust/cxx.h
//!   include/brulion-bridge/<name>.rs.h      what C++ includes: #include "brulion-bridge/crypto.rs.h"
//!   src/<name>.rs.cc                        compiled into brulion_core_bridge (src/core/bridge)
//!
//! A file is written only when its contents change, so CMake recompiles only what changed. A
//! bridge is a file directly in src/ with a line starting `#[cxx::bridge` (CMake finds the same
//! files the same way).
//! Without the variable (cargo clippy, cargo test) nothing is written.

use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=BRULION_CXXBRIDGE_DIR");
    println!("cargo:rerun-if-changed=src");
    // The rustc this is built with, for the log's session line (bridge::rustVersion()).
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let version = std::process::Command::new(rustc)
        .arg("--version")
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|text| text.split_whitespace().nth(1).map(str::to_owned))
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=BRULION_RUSTC_VERSION={version}");
    let target = std::env::var("TARGET").unwrap_or_else(|_| "unknown".into());
    println!("cargo:rustc-env=BRULION_RUST_TARGET={target}");

    let Some(out) = std::env::var_os("BRULION_CXXBRIDGE_DIR").map(PathBuf::from) else {
        return;
    };
    let header = std::env::var_os("DEP_CXXBRIDGE1_HEADER")
        .map(PathBuf::from)
        .expect("cxx's build script names its header (DEP_CXXBRIDGE1_HEADER)");
    write_if_changed(
        &out.join("include/rust/cxx.h"),
        &fs::read(&header).expect("cxx.h is readable"),
    );

    let mut bridges: Vec<PathBuf> = fs::read_dir("src")
        .expect("src/ is readable")
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
        .collect();
    bridges.sort();
    for path in bridges {
        let source = fs::read_to_string(&path).expect("a bridge is UTF-8");
        if !source
            .lines()
            .any(|line| line.trim_start().starts_with("#[cxx::bridge"))
        {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .expect("a file name");
        let tokens: proc_macro2::TokenStream = source
            .parse()
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let generated = cxx_gen::generate_header_and_cc(tokens, &cxx_gen::Opt::default())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        write_if_changed(
            &out.join(format!("include/brulion-bridge/{name}.rs.h")),
            &generated.header,
        );
        write_if_changed(
            &out.join(format!("src/{name}.rs.cc")),
            &generated.implementation,
        );
    }
}

fn write_if_changed(path: &Path, contents: &[u8]) {
    if fs::read(path).is_ok_and(|old| old == contents) {
        return;
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    }
    fs::write(path, contents).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}
