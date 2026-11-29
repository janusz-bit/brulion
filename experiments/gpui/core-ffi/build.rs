// Compiles the shim against Brulion's core headers and links the core's static libraries from a
// Brulion build (BRULION_BUILD_DIR) and Qt 6 Core (pkg-config, Brulion's dev shell).
use std::{env, path::PathBuf, process::Command};

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../..").canonicalize().unwrap();
    let build = env::var("BRULION_BUILD_DIR").map(PathBuf::from).unwrap_or_else(|_| root.join("build-bench"));
    let qt = |what: &str| -> Vec<String> {
        let out = Command::new("pkg-config").args([what, "Qt6Core"]).output().expect("pkg-config");
        String::from_utf8(out.stdout).unwrap().split_whitespace().map(str::to_string).collect()
    };
    let mut b = cxx_build::bridge("src/lib.rs");
    b.file("src/shim.cpp").include(root.join("src/core")).std("c++20").flag_if_supported("-fPIC");
    for f in ["QT_NO_KEYWORDS", "QT_NO_CAST_FROM_ASCII"] {
        b.define(f, None);
    }
    for flag in qt("--cflags") {
        b.flag(&flag);
    }
    b.compile("brulion_core_ffi_shim");
    // The core's closure of parseNote: markdown → dates → text → util, then Qt 6 Core.
    for (dir, lib) in [("markdown", "markdown"), ("dates", "dates"), ("text", "text"), ("util", "util")] {
        println!("cargo:rustc-link-search=native={}", build.join("src/core").join(dir).display());
        println!("cargo:rustc-link-lib=static=brulion_core_{lib}");
    }
    for flag in qt("--libs") {
        if let Some(dir) = flag.strip_prefix("-L") {
            println!("cargo:rustc-link-search=native={dir}");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
        } else if let Some(lib) = flag.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
    println!("cargo:rustc-link-lib=stdc++");
    println!("cargo:rerun-if-changed=src/shim.cpp");
    println!("cargo:rerun-if-changed=src/shim.h");
    println!("cargo:rerun-if-env-changed=BRULION_BUILD_DIR");
}
