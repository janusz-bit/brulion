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
pub mod middleware;
pub mod page;
pub mod relink;
pub mod sandbox;
pub mod seams;
pub mod source_hash;
pub mod toolchain;

pub use abi::{
    ABI_VERSION, ABI_VERSION_V1, ABI_VERSION_V2, AppTimerRecord, CallRequest, CallResponse,
    DEFAULT_MIDDLEWARE_FUEL, DEFAULT_SEAM_FUEL, EXPORT_DISPOSE, KNOWN_MIDDLEWARE_STAGES,
    KNOWN_SEAMS, MAX_FOLLOW_UP_PROMPT_BYTES, MAX_IPC_BYTES, MAX_MANIFEST_BYTES,
    MAX_MIDDLEWARE_CHAIN, MAX_MIDDLEWARE_STEP_MS, MAX_PRESET_ID_CHARS, MAX_PRESETS,
    MAX_PROFILE_BYTES, MAX_PROMPT_SECTION_BYTES, MAX_TOOL_OUTPUT_BYTES,
    MAX_TOTAL_PROMPT_SECTIONS_BYTES, MAX_TURN_CONTINUATIONS, ManifestCommand, ManifestDecorator,
    ManifestDocs, ManifestMacro, ManifestSeam, ManifestTool, ManifestToolset, ManifestVariable,
    ManifestView, PluginDocHeading, PluginDocReadResult, PluginDocSummary, PluginEffect,
    PluginEffectKind, PluginManifest, RuntimeInspectSnapshot, RuntimePluginInspect,
    canonical_cap_permission, cut_utf8, extract_markdown_outline, extract_markdown_section,
    is_known_middleware_stage, is_known_seam, is_valid_plugin_id, json_to_variant,
    json_to_variant_map, longest_backticks, strip_control_chars, validate_dependency_graph,
    validate_manifest_v2, variant_map_to_json, variant_to_json, wrap_untrusted_plugin_data,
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
pub use middleware::{
    AgentPreStepInput, AgentPreStepResult, AgentTurnStoppingInput, AgentTurnStoppingResult,
    MiddlewareAuditEvent, MiddlewareParticipant, MiddlewareStage, ToolsPostExecuteInput,
    ToolsPostExecuteResult, ToolsPreExecuteInput, ToolsPreExecuteResult,
    order_and_cap_middleware_chain, run_agent_pre_step, run_agent_pre_step_with_clock,
    run_agent_turn_stopping, run_agent_turn_stopping_with_clock, run_tools_post_execute,
    run_tools_post_execute_with_clock, run_tools_pre_execute, run_tools_pre_execute_with_clock,
    sanitize_audit_summary,
};
pub use page::{
    MAX_WASM_BYTES, PLUGIN_TAGS, PackPluginOptions, SPECIAL_FOLDERS, WASM_MAGIC, WasmBlockEncoding,
    WasmPayloadSource, WasmPluginPage, default_plugin_folder, is_wasm_plugin_folder,
    is_wasm_plugin_page, pack_wasm_plugin_note, read_wasm_plugin_page,
    update_wasm_plugin_note_preserving_prose, verify_wasm_sha256, wasm_approved_store_key,
    wasm_bytes_sha256, wasm_plugin_hash,
};
pub use relink::{
    WasmImportDesc, WasmImportEntry, WasmRelinkError, WasmSection, decode_uleb128_u32,
    encode_import_section_payload, encode_uleb128_u32, encode_wasm_module, inspect_wasm_imports,
    inspect_wasm_sections, is_allowed_brulion_import, is_canonical_brulion_import,
    relink_brulion_wasm_imports, relink_import_entry, validate_wasm_header, validate_zero_wasi,
};
pub use sandbox::{
    WasmInspectSummary, check_wasm_plugin, check_wasm_plugin_page, inspect_wasm_compiled,
    inspect_wasm_manifest,
};
pub use seams::{
    DecodedImporterFile, ExporterSeamInput, ExporterSeamOutput, ImporterOutputFile,
    ImporterSeamInput, ImporterSeamOutput, PromptSectionInput, PromptSectionOutput, SeamInputFile,
    SeamKind, ToolCallInput, ToolCallScope, WebhookTriggerInput, WebhookTriggerOutput,
    cap_prompt_sections, parse_prompt_section_output, sanitize_export_filename,
    sanitize_prompt_section, validate_exporter_output, validate_importer_output,
    validate_webhook_trigger_output,
};
pub use toolchain::{
    BLOOD_TOOLCHAIN_UNAVAILABLE_CODE, BloodToolchainError, BloodToolchainPaths,
    BloodToolchainStatus, contains_forbidden_path_chars, current_toolchain_platform,
    discover_blood_binary, discover_blood_toolchain, discover_wasm_ld, parse_blood_package_caps,
    probe_blood_toolchain, validate_blood_package_caps, validate_executable_path,
};
pub use wasmi::{Engine as WasmiEngine, Module as WasmiModule};
