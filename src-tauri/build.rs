fn main() {
    // `platform_desktop` reads it with `option_env!`: store builds set `BRULION_UPDATE_CHECK=0`.
    println!("cargo:rerun-if-env-changed=BRULION_UPDATE_CHECK");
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
