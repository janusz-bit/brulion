//! Tauri-independent host runtime and platform-neutral persistence/event/token layer.
//!
//! `brulion-app-host` separates pure host responsibilities from `src-tauri/` so that the current
//! Tauri v2 shell and future native platform frontends (SwiftUI on macOS/iOS, Jetpack Compose on
//! Android, GTK4/Libadwaita on Linux, WinUI 3 on Windows) — as well as C ABI clients via
//! `brulion-platform-ffi` — share one tested Rust implementation of:
//!
//! * [`clock::SystemHostClock`] — OS wall/monotonic clock bridging to [`brulion_host::Clock`],
//! * [`directories::HostDirectories`] — platform config/data/default-vault directories,
//! * [`events`] — transport-agnostic [`events::HostEvent`] and [`events::HostEventSink`],
//! * [`keychain`] — OS credential storage (Secret Service, macOS Keychain, Windows DPAPI,
//!   Android fallback, atomic `0600` file fallback),
//! * [`paths`] — lexical/canonical vault path jail and atomic `shell-state.json` persistence,
//! * [`runtime::HostRuntime`] — UI-agnostic RPC dispatcher over [`brulion_app_shell::AppShell`]
//!   with persisted vault/settings state and event-sink delivery,
//! * [`tokens`] — deterministic Nocny 2 / Papier 2 design-token export derived from
//!   [`brulion_app_ui::palette`] and `DESIGN.md`.

#![forbid(unsafe_code)]

pub mod clock;
pub mod directories;
pub mod events;
pub mod keychain;
pub mod paths;
pub mod runtime;
#[cfg(test)]
pub(crate) mod test_support;
pub mod tokens;

pub use clock::SystemHostClock;
pub use directories::HostDirectories;
pub use events::{
    BufferedEventSink, CallbackEventSink, HostEvent, HostEventSink, NoopEventSink,
    SHELL_EVENT_CHANNEL,
};
pub use runtime::HostRuntime;
pub use tokens::{DesignTokensDocument, export_design_tokens, export_design_tokens_json};
