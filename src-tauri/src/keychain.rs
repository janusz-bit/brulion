//! OS Keychain credential storage re-exported from [`brulion_app_host::keychain`].
//!
//! Extracted into the Tauri-independent `brulion-app-host` crate so future native platform shells
//! (SwiftUI, Jetpack Compose, GTK4, WinUI 3) share the exact same keychain/sentinel handling.

#![forbid(unsafe_code)]

pub use brulion_app_host::keychain::*;
