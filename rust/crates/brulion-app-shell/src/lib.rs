//! Pure-Rust unified application shell implementing the typed JSON-RPC & `ShellEvent` contract
//! shared by BOTH Tauri v2 (`src-tauri/`) and the browser WebAssembly build (`brulion-wasm`).
//!
//! No Qt, no Tauri, no async runtime, and no direct `std::fs` calls: all file access operates
//! through `brulion_vault::VaultFs` (working identically over `StdFs`, `MemFs`, or a WASM host
//! filesystem) and all time queries go through `brulion_host::Clock`.
//!
//! # Modules
//!
//! * [`protocol`] — Strongly-typed `Serialize`/`Deserialize` payloads for all 155 RPC methods
//!   in `web/src/rpc/protocol.ts` (38 core, 11 M2, 16 M3/M4, 1 Phase 12 rich-blocks,
//!   16 Wave 7A vault lifecycle/periodic/templates/stats/QR, 9 Wave 8 encrypted notes & app-lock,
//!   13 Wave 9 dates, Vim mode, comments, custom theme pages, and SVG drawing methods,
//!   2 notebook deletion & offline documentation methods, and 27 Obsidian parity methods),
//!   extended [`EditorCommand`] variants, [`ShellEvent`], and [`RpcError`].
//! * [`docs_vault`] — Build-time compressed offline Brulion Documentation notebooks (`en`/`pl`/`de`)
//!   and non-destructive sync into the local documentation vault.
//! * [`shell`] — Stateful [`AppShell`] wiring `brulion-vault`, `brulion-index`,
//!   `brulion-markdown`, `brulion-notebook`, `brulion-periodic`, `brulion-reminders`,
//!   `brulion-backup`, `brulion-io`, `brulion-extensions`, `brulion-fsrsfit`, `brulion-canvas`,
//!   `brulion-calc`, `brulion-dataview`, `brulion-diagram`, `brulion-chart`, `brulion-stats`,
//!   `brulion-qr`, `brulion-applock`, `brulion-crypto`, `brulion-encryption`, `brulion-dates`,
//!   `brulion-vim`, `brulion-comments`, `brulion-drawing`, and `brulion-app-ui`.
//! * [`theme`] — Nocny 2 / Papier 2 / classic `--brulion-*` CSS custom property generation backed
//!   by `brulion_app_ui::palette::ThemeColors` with live `themepage` token overrides.

#![forbid(unsafe_code)]

mod agent_threads;
mod attachment_search;
mod conflict_host;
mod device_state;
mod device_store;
pub mod docs_vault;
mod editor;
mod editor_extras;
mod editor_views_m6b;
mod ext_command;
mod ext_overlay;
pub mod ext_registry;
mod extensions_m9b;
pub mod external_changes;
mod gym;
mod gym_catalog;
mod gym_media;
mod gym_set_item;
pub mod html_paste;
mod index_cache;
pub mod io_bridge;
mod lifecycle;
mod methods;
mod notebook_scope;
mod obsidian_features;
mod open_notes;
mod page_append;
pub mod paper_pdf;
mod pdf_text;
mod planning;
pub mod plugin_profiles;
pub mod plugin_seams;
pub mod protocol;
mod rich_blocks;
mod security;
mod settings_parity_m7;
pub mod shell;
pub mod slot_resolver;
mod spell_writing;
mod store_file;
pub use spell_writing::{SpellSuggestJob, SpellSuggestPlan};
mod study;
pub mod theme;
mod tracking_fs;
mod unwritten;
pub mod utf16;
mod vault_ops;
mod views;
mod widgets_bridge;
mod workspace_tools;

pub use brulion_notebook::{Job as WorkerJob, LoaderStats as IndexLoadStats, WorkerPool};
pub use device_state::DeviceStateConfig;
pub use docs_vault::{
    DEFAULT_DOCS_BASE_DIR, DocsSyncOutcome, EmbeddedGuidePage, docs_notebook_folder_for,
    docs_vault_path, docs_welcome_page_for, embedded_guide_pages, is_docs_vault_path,
};
pub use ext_overlay::{
    MAX_EXTENSION_LABEL_CHARS, MAX_PALETTE_COMMANDS, is_restricted_app_setting,
    normalize_replaceable_view_id, one_line_label, overlay_tag_styles, palette_commands,
    suggested_key, variant_map_to_json_map,
};
pub use extensions_m9b::{approval_fingerprint_bytes, source_fingerprint};
pub use external_changes::{
    ExternalChange, ExternalChangeKind, ExternalChangesApplied, FullReloadReason,
};
pub use gym_catalog::search_gym_exercises;
pub use gym_media::picture_urls as gym_picture_urls;
pub use index_cache::{INDEX_CACHE_FILE, IndexCacheConfig, IndexCacheStep, index_cache_path};
pub use notebook_scope::{is_about_open_notebook, is_same_notebook};
pub use paper_pdf::{PaperPdfOptions, PaperPdfRenderer, render_paper_document_to_pdf};
pub use plugin_profiles::{
    DEVICE_STORE_PLUGIN_PROFILE_KEY, DevicePluginProfileState, DiscoveredPluginRecord,
    NotebookProfileData, ParsedNotebookProfile, ProfileResolveContext, SessionPluginProfileState,
    builtin_presets, extract_plugins_block, is_forbidden_notebook_profile_key, is_valid_preset_id,
    merge_notebook_profiles, parse_notebook_profile_toml, parse_toolset_key,
    resolve_plugin_profile, serialize_notebook_profile_toml,
};
pub use plugin_seams::{
    build_plugin_io_formats, filter_plugin_imported_files, parse_plugin_format_id,
    validate_plugin_import_path,
};
pub use protocol::*;
pub use security::note_display_title;
pub use shell::{AppShell, ShellConfig};
pub use slot_resolver::{
    MAX_WRAP_DEPTH, SlotLimits, SlotResolvePolicy, WrapResolution, eval_chain, is_protected_slot,
    normalize_slot_id, parse_slot_cardinality, resolve_chain_slot, resolve_keyed_slot,
    resolve_list_slot, resolve_single_slot, resolve_wrap_slot, slot_limits,
};
pub use theme::{
    compute_css_variables, normalize_dark_surface, normalize_light_surface, shell_background_rgb,
};
pub use utf16::{byte_to_utf16_offset, utf16_to_byte_offset};
