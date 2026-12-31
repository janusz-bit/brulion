//! Pure-Rust sandboxed WebAssembly plugin runtime for Brulion over [`wasmi`].
//!
//! Runs alongside Brulion's Luau scripting engine (`brulion-extensions`), sharing the same
//! [`brulion_extensions::Host`], [`brulion_extensions::viewtree`], permission model, and
//! suspend/resume semantics (`ask`, `choose`, `form`, `ai`).
//!
//! Because `wasmi` is 100% pure Rust (zero C/C++ dependencies), WASM plugins execute identically
//! across Tauri desktop, Android, `brulion-cli`, and the browser WebAssembly shell (`src-wasm`).
//!
//! User-installed WASM plugins live as Markdown notes inside a special notebook folder
//! (`Plugins/`, `Wtyczki/`, or `Erweiterungen/`) — either embedding their binary inside a
//! ```` ```wasm ```` / ```` ```wasm+gzip ```` base64 code block or linking a companion `.wasm` file
//! via `wasm:: filename.wasm`.

#![forbid(unsafe_code)]

pub mod abi;
pub mod builtin;
pub mod engine;
mod host_dispatch;
pub mod page;
pub mod sandbox;
pub mod source_hash;

pub use abi::{
    ABI_VERSION, ABI_VERSION_V1, ABI_VERSION_V2, AppTimerRecord, CallRequest, CallResponse,
    EXPORT_DISPOSE, MAX_MANIFEST_BYTES, ManifestCommand, ManifestDecorator, ManifestDocs,
    ManifestMacro, ManifestSeam, ManifestTool, ManifestToolset, ManifestVariable, ManifestView,
    PluginDocHeading, PluginDocReadResult, PluginDocSummary, PluginEffect, PluginEffectKind,
    PluginManifest, RuntimeInspectSnapshot, RuntimePluginInspect, canonical_cap_permission,
    extract_markdown_outline, extract_markdown_section, is_valid_plugin_id, json_to_variant,
    json_to_variant_map, validate_dependency_graph, validate_manifest_v2, variant_map_to_json,
    variant_to_json,
};
pub use builtin::{
    BuiltinCommand, BuiltinWasmPlugin, builtin_plugin_commands, builtin_wasm_plugin,
    builtin_wasm_plugins, has_builtin_wasm,
};
pub use engine::{
    DEFAULT_CALL_FUEL, DEFAULT_MACRO_FUEL, WasmEngine, WasmLimits, WasmPlugin, compile_module,
    new_wasmi_engine,
};
pub use host_dispatch::AppDecorator;
pub use page::{
    MAX_WASM_BYTES, PLUGIN_TAGS, PackPluginOptions, SPECIAL_FOLDERS, WASM_MAGIC, WasmBlockEncoding,
    WasmPayloadSource, WasmPluginPage, default_plugin_folder, is_wasm_plugin_folder,
    is_wasm_plugin_page, pack_wasm_plugin_note, read_wasm_plugin_page, verify_wasm_sha256,
    wasm_approved_store_key, wasm_bytes_sha256, wasm_plugin_hash,
};
pub use sandbox::{
    WasmInspectSummary, check_wasm_plugin, check_wasm_plugin_page, inspect_wasm_compiled,
    inspect_wasm_manifest,
};
pub use wasmi::{Engine as WasmiEngine, Module as WasmiModule};
