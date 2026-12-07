//! Pure-Rust unified application shell implementing the typed JSON-RPC & `ShellEvent` contract
//! shared by BOTH Tauri v2 (`src-tauri/`) and the browser WebAssembly build (`brulion-wasm`).
//!
//! No Qt, no Tauri, no async runtime, and no direct `std::fs` calls: all file access operates
//! through `brulion_vault::VaultFs` (working identically over `StdFs`, `MemFs`, or a WASM host
//! filesystem) and all time queries go through `brulion_host::Clock`.
//!
//! # Modules
//!
//! * [`protocol`] — Strongly-typed `Serialize`/`Deserialize` payloads for all 49 RPC methods
//!   (the 38 core methods of `web/src/rpc/protocol.ts` plus the 11 Phase 9 M2 extensions),
//!   extended [`EditorCommand`] variants, [`ShellEvent`], and [`RpcError`].
//! * [`shell`] — Stateful [`AppShell`] wiring `brulion-vault`, `brulion-index`,
//!   `brulion-markdown`, `brulion-notebook`, `brulion-reminders`, `brulion-backup`, `brulion-io`,
//!   `brulion-extensions`, and `brulion-app-ui`.
//! * [`theme`] — Nocny 2 / Papier 2 / classic `--brulion-*` CSS custom property generation backed
//!   by `brulion_app_ui::palette::ThemeColors`.

#![forbid(unsafe_code)]

mod editor;
mod planning;
pub mod protocol;
pub mod shell;
pub mod theme;
mod vault_ops;
mod views;

pub use protocol::*;
pub use shell::{AppShell, ShellConfig};
pub use theme::compute_css_variables;
