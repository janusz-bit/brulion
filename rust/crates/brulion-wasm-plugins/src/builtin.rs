//! Built-in WebAssembly plugins (`nawyki`, `silownia`, `fiszki`, `asystent`), compiled from
//! `plugins/` to `wasm32-unknown-unknown`, compressed at build time with raw DEFLATE, and inflated
//! lazily on first load.
//!
//! Bundled read-only data catalogs (`exercises.json`, `exercise-instructions.json`,
//! `exercise-instructions-pl.json`, `EXTENSIONS.md`) are reused directly from
//! `brulion_extensions::builtin` so zero binary payload is duplicated.

use std::collections::BTreeMap;
use std::io::Read;
use std::sync::OnceLock;

use brulion_extensions::builtin::{builtin_extension, builtin_for};
use flate2::read::DeflateDecoder;
use serde::Deserialize;

use crate::engine::WasmPlugin;

/// Metadata and lazy binary payload for a built-in WASM plugin.
#[derive(Debug, Clone)]
pub struct BuiltinWasmPlugin {
    pub plugin: WasmPlugin,
    pub title_en: &'static str,
    pub title_pl: &'static str,
    pub title_de: &'static str,
}

fn inflate_cached(slot: &'static OnceLock<Vec<u8>>, deflate: &'static [u8]) -> Vec<u8> {
    if deflate.is_empty() {
        return Vec::new();
    }
    slot.get_or_init(|| {
        let mut decoder = DeflateDecoder::new(deflate);
        let mut out = Vec::new();
        decoder
            .read_to_end(&mut out)
            .expect("built-in WASM plugin DEFLATE decompression failed");
        out
    })
    .clone()
}

fn build_plugin(
    id: &'static str,
    slot: &'static OnceLock<Vec<u8>>,
    deflate: &'static [u8],
    permissions: &[&str],
) -> WasmPlugin {
    let bytes = inflate_cached(slot, deflate);
    let luau_builtin = builtin_extension(id);
    WasmPlugin {
        id: id.into(),
        name: id.into(),
        bytes,
        permissions: permissions.iter().map(|s| (*s).to_string()).collect(),
        data: luau_builtin.data,
        ephemeral: false,
    }
}

/// Returns a single built-in WASM plugin by id (`"nawyki"`, `"silownia"`, `"fiszki"`,
/// `"asystent"`), or `None` if unknown or not yet compiled into this build.
pub fn builtin_wasm_plugin(id: &str) -> Option<WasmPlugin> {
    let mapped = builtin_for(id);
    let canonical = if mapped.is_empty() {
        id
    } else {
        mapped.as_str()
    };
    let plugin = match canonical {
        "nawyki" => {
            static BIN: OnceLock<Vec<u8>> = OnceLock::new();
            build_plugin(
                "nawyki",
                &BIN,
                include_bytes!(concat!(env!("OUT_DIR"), "/nawyki.wasm.deflate")),
                &["write"],
            )
        }
        "silownia" => {
            static BIN: OnceLock<Vec<u8>> = OnceLock::new();
            build_plugin(
                "silownia",
                &BIN,
                include_bytes!(concat!(env!("OUT_DIR"), "/silownia.wasm.deflate")),
                &["write"],
            )
        }
        "fiszki" => {
            static BIN: OnceLock<Vec<u8>> = OnceLock::new();
            build_plugin(
                "fiszki",
                &BIN,
                include_bytes!(concat!(env!("OUT_DIR"), "/fiszki.wasm.deflate")),
                &["write"],
            )
        }
        "asystent" => {
            static BIN: OnceLock<Vec<u8>> = OnceLock::new();
            build_plugin(
                "asystent",
                &BIN,
                include_bytes!(concat!(env!("OUT_DIR"), "/asystent.wasm.deflate")),
                &["ai", "app", "write"],
            )
        }
        _ => return None,
    };
    if plugin.bytes.is_empty() {
        None
    } else {
        Some(plugin)
    }
}

/// Returns all built-in WASM plugins compiled into this build (in Brulion's canonical order:
/// `silownia`, `asystent`, `nawyki`, `fiszki`).
pub fn builtin_wasm_plugins() -> Vec<BuiltinWasmPlugin> {
    let specs: &[(&str, &str, &str, &str)] = &[
        ("silownia", "Gym", "Siłownia", "Training"),
        ("asystent", "AI assistant", "Asystent AI", "KI-Assistent"),
        ("nawyki", "Habits", "Nawyki", "Gewohnheiten"),
        ("fiszki", "Flashcards", "Fiszki", "Lernkarten"),
    ];
    let mut out = Vec::new();
    for &(id, title_en, title_pl, title_de) in specs {
        if let Some(plugin) = builtin_wasm_plugin(id) {
            out.push(BuiltinWasmPlugin {
                plugin,
                title_en,
                title_pl,
                title_de,
            });
        }
    }
    out
}

/// Returns whether a built-in plugin `id` has a compiled WASM binary embedded in this build.
pub fn has_builtin_wasm(id: &str) -> bool {
    builtin_wasm_plugin(id).is_some()
}

/// A command of a built-in plugin as a list of commands shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltinCommand {
    pub name: String,
    pub label: String,
}

/// `builtin/commands.json`: plugin id → its offered commands in order, each with its labels.
type CommandLists = BTreeMap<String, Vec<ListedCommand>>;

#[derive(Debug, Deserialize)]
struct ListedCommand {
    name: String,
    /// By interface language: "en", "pl", "de".
    labels: BTreeMap<String, String>,
}

/// The commands the built-in plugin `id` registers for lists to offer
/// (`brulion_extensions::CommandInfo::is_offered`), in the interface language `lang`.
///
/// Read from `builtin/commands.json`, which is written from the plugins' own manifests and which
/// `tests/builtin_commands.rs` compares with them: starting the app must not compile the plugins
/// only to name their commands.
pub fn builtin_plugin_commands(id: &str, lang: &str) -> Vec<BuiltinCommand> {
    static LISTS: OnceLock<CommandLists> = OnceLock::new();
    let lists = LISTS.get_or_init(|| {
        serde_json::from_str(include_str!("../builtin/commands.json")).unwrap_or_default()
    });
    lists
        .get(id)
        .into_iter()
        .flatten()
        .map(|c| BuiltinCommand {
            label: c
                .labels
                .get(lang)
                .or_else(|| c.labels.get("en"))
                .unwrap_or(&c.name)
                .clone(),
            name: c.name.clone(),
        })
        .collect()
}
