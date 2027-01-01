//! Brulion's extension host contract, pure-Rust types, view tree, reactions, app API, themes,
//! macros, and built-in metadata.
//!
//! The legacy C++ scripting engine was removed in Plugin Kernel Stage 2. All plugins
//! execute strictly inside the pure-Rust `wasmi` WebAssembly runtime (`brulion-wasm-plugins`).

#![forbid(unsafe_code)]

pub mod appapi;
pub mod blockedit;
pub mod builtin;
pub mod events;
pub mod host;
pub mod macros;
pub mod notebookhost;
pub mod pageextension;
pub mod reactions;
pub mod share;
pub mod text;
pub mod themepage;
pub mod types;
pub mod viewtree;

pub use host::{
    BlockQuery, Host, InsertAt, ModuleSource, NoteLink, NotifySpec, PageQuery, TimerSpec, Variant,
    VariantExt, VariantMap, vmap, vtext,
};
pub use text::QuestionLimits;
pub use types::{
    CallResult, CommandInfo, DataValue, Extension, HOOK_EVENTS, HookInfo, Limits, MacroInfo, Reads,
    Status, ThemeInfo, VariableInfo, ViewInfo, hook_events, resolved_data, source_bytes,
    source_text,
};
