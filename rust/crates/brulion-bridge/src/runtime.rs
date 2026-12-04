//! The Rust side's start: `brulion::bridge::installRust()` (src/core/bridge/runtime.h) calls
//! [`init`] once the C++ logger and the QCoreApplication exist — in the app, brulion-cli and
//! Android's background processes, on every platform.

#[cxx::bridge(namespace = "brulion::rs")]
mod ffi {
    extern "Rust" {
        /// Installs the log sink, the panic hook and Qt's translator (idempotent).
        fn init();
        /// "1.100.0": the Rust this was compiled with (the log's session line).
        fn rust_version() -> &'static str;
        /// The crate's version, Brulion's ("0.36.8").
        fn bridge_version() -> &'static str;
        /// The Rust target this was compiled for ("x86_64-unknown-linux-gnu").
        fn rust_target() -> &'static str;
    }
}

fn init() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        crate::log::install();
        crate::tr::install();
        log::debug!(target: "brulion.rust", "Rust {} ({}) ready", rust_version(), rust_target());
    });
}

fn rust_version() -> &'static str {
    env!("BRULION_RUSTC_VERSION")
}

fn bridge_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn rust_target() -> &'static str {
    env!("BRULION_RUST_TARGET")
}
