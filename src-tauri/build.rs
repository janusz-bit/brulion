fn main() {
    // `platform_desktop` reads it with `option_env!`: store builds set `BRULION_UPDATE_CHECK=0`.
    println!("cargo:rerun-if-env-changed=BRULION_UPDATE_CHECK");
    link_blood_engine_if_enabled();
    tauri_build::build();

    // `tauri-build` links the compiled Common Controls v6 application manifest (`resource.lib` /
    // `libresource.a`) only into `[[bin]]` targets (`cargo:rustc-link-arg-bins`), leaving
    // `[[test]]` integration test binaries on Windows without the ComCtl32 v6 SxS manifest
    // (`0xc0000139 STATUS_ENTRYPOINT_NOT_FOUND` on `TaskDialogIndirect`). Link the same resource
    // into `[[test]]` targets without duplicating it in `brulion.exe`.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && let Ok(out_dir) = std::env::var("OUT_DIR")
    {
        for name in ["resource.lib", "libresource.a"] {
            let path = std::path::Path::new(&out_dir).join(name);
            if path.is_file() {
                println!("cargo:rustc-link-arg-tests={}", path.display());
                break;
            }
        }
    }
}

fn link_blood_engine_if_enabled() {
    println!("cargo:rerun-if-env-changed=BRULION_BLOOD_LIB_DIR");
    println!("cargo:rerun-if-env-changed=BRULION_BLOOD_LINK_KIND");

    if std::env::var_os("CARGO_FEATURE_BLOOD_ENGINE").is_none() {
        return;
    }

    let manifest_dir = std::path::PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR must be set"),
    );
    let lib_dir = std::env::var("BRULION_BLOOD_LIB_DIR")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| manifest_dir.join("../blood/cabi/build"));
    let lib_dir = lib_dir.canonicalize().unwrap_or(lib_dir);

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let dylib_name = match target_os.as_str() {
        "windows" => "brulion_blood.dll",
        "macos" | "ios" => "libbrulion_blood.dylib",
        _ => "libbrulion_blood.so",
    };
    let static_name = match target_os.as_str() {
        "windows" => "brulion_blood.lib",
        _ => "libbrulion_blood.a",
    };

    let dylib_path = lib_dir.join(dylib_name);
    let static_path = lib_dir.join(static_name);
    let requested = std::env::var("BRULION_BLOOD_LINK_KIND")
        .ok()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let (link_kind, artifact_path) = match requested.as_deref() {
        Some("static") => ("static", static_path),
        Some("dylib") => ("dylib", dylib_path),
        Some(other) => {
            panic!("Invalid BRULION_BLOOD_LINK_KIND='{other}': expected 'static' or 'dylib'")
        }
        None => {
            if dylib_path.is_file() {
                ("dylib", dylib_path)
            } else {
                ("static", static_path)
            }
        }
    };

    if !artifact_path.is_file() {
        panic!(
            "Cargo feature `blood-engine` requires `{}` (not found in `{}`). \
             Build it first with `./blood/scripts/build-cabi.sh` or set `BRULION_BLOOD_LIB_DIR`.",
            artifact_path.display(),
            lib_dir.display()
        );
    }

    println!("cargo:rerun-if-changed={}", artifact_path.display());
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib={link_kind}=brulion_blood");

    if link_kind == "dylib" && matches!(target_os.as_str(), "linux" | "macos") {
        let rpath = format!("-Wl,-rpath,{}", lib_dir.display());
        println!("cargo:rustc-link-arg={rpath}");
    }
}
