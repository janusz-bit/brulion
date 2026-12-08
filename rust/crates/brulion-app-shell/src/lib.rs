//! Pure-Rust unified application shell implementing the typed JSON-RPC & `ShellEvent` contract
//! shared by BOTH Tauri v2 (`src-tauri/`) and the browser WebAssembly build (`brulion-wasm`).
//!
//! No Qt, no Tauri, no async runtime, and no direct `std::fs` calls: all file access operates
//! through `brulion_vault::VaultFs` (working identically over `StdFs`, `MemFs`, or a WASM host
//! filesystem) and all time queries go through `brulion_host::Clock`.
//!
//! # Modules
//!
//! * [`protocol`] — Strongly-typed `Serialize`/`Deserialize` payloads for all 91 RPC methods
//!   in `web/src/rpc/protocol.ts` (38 core + 11 M2 + 16 M3/M4 + 1 Phase 12 rich-blocks +
//!   16 Wave 7A vault lifecycle, periodic notes, templates, stats & QR methods + 9 Wave 8
//!   encrypted notes & cryptographic app-lock methods),
//!   extended [`EditorCommand`] variants, [`ShellEvent`], and [`RpcError`].
//! * [`shell`] — Stateful [`AppShell`] wiring `brulion-vault`, `brulion-index`,
//!   `brulion-markdown`, `brulion-notebook`, `brulion-periodic`, `brulion-reminders`,
//!   `brulion-backup`, `brulion-io`, `brulion-extensions`, `brulion-fsrsfit`, `brulion-canvas`,
//!   `brulion-calc`, `brulion-dataview`, `brulion-diagram`, `brulion-chart`, `brulion-stats`,
//!   `brulion-qr`, `brulion-applock`, `brulion-crypto`, `brulion-encryption`, and `brulion-app-ui`.
//! * [`theme`] — Nocny 2 / Papier 2 / classic `--brulion-*` CSS custom property generation backed
//!   by `brulion_app_ui::palette::ThemeColors`.

#![forbid(unsafe_code)]

mod editor;
mod lifecycle;
mod planning;
pub mod protocol;
mod rich_blocks;
mod security;
pub mod shell;
mod study;
pub mod theme;
mod vault_ops;
mod views;
mod workspace_tools;

pub use protocol::*;
pub use shell::{AppShell, ShellConfig};
pub use theme::compute_css_variables;
