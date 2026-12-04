// `cfg(freedesktop)`: the Linux and BSD desktops (Wayland, X11), where the host reaches the
// desktop's services beside winit (src/clipboard.rs, src/desktop.rs).
fn main() {
    println!("cargo::rustc-check-cfg=cfg(freedesktop)");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let family = std::env::var("CARGO_CFG_TARGET_FAMILY").unwrap_or_default();
    if family.split(',').any(|f| f == "unix") && !matches!(os.as_str(), "android" | "macos" | "ios")
    {
        println!("cargo::rustc-cfg=freedesktop");
    }
}
