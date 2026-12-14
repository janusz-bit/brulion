fn main() {
    // `platform_desktop` reads it with `option_env!`: store builds set `BRULION_UPDATE_CHECK=0`.
    println!("cargo:rerun-if-env-changed=BRULION_UPDATE_CHECK");
    tauri_build::build()
}
