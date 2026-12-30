//! Typed JSON-RPC request/response payloads and `ShellEvent` notifications (`camelCase` fields,
//! exact enum tags) for every RPC method of the typed table in `crate::methods`. The frontend's
//! TypeScript types (`web/src/rpc/protocol.generated.ts`) are generated from these types by
//! `brulion-rpc-tsgen` through their JSON Schema (the `schema` feature derives
//! `schemars::JsonSchema` on each; docs/TAURI.md, "The RPC contract").
//!
//! **Text positions:** every character offset, cursor, column, or span exchanged over JSON-RPC
//! (`SplitBlock::offset`, `EditorInputRuleParams`/`EditorInputRuleResult`, `SpellMarkDto`,
//! `InlineEncryptedSpanDto`, `EncryptionEncryptInlineParams`, `TemplatesInsertResult::cursor_offset`,
//! and `VimFeedParams`/`VimFeedResult`/`VimPositionDto`) is measured in **UTF-16 code units** of
//! the string held by the web frontend and converted to/from internal UTF-8 byte offsets at the
//! RPC boundary (`crate::utf16`).

pub use crate::methods::{
    PayloadSchema, RPC_METHODS, RpcMethod, RpcMethodVisitor, rpc_method, visit_rpc_methods,
};

mod agents;
mod canvas_bases;
mod core;
mod editor;
mod events;
mod extensions;
mod gym;
mod io;
mod lifecycle;
mod pages;
mod planning;
mod rich_blocks;
mod search_graph;
mod settings;
mod study;
mod sync_security;
mod vault;

pub use self::agents::*;
pub use self::canvas_bases::*;
pub use self::core::*;
pub use self::editor::*;
pub use self::events::*;
pub use self::extensions::*;
pub use self::gym::*;
pub use self::io::*;
pub use self::lifecycle::*;
pub use self::pages::*;
pub use self::planning::*;
pub use self::rich_blocks::*;
pub use self::search_graph::*;
pub use self::settings::*;
pub use self::study::*;
pub use self::sync_security::*;
pub use self::vault::*;
