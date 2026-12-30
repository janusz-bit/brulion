//! Single source of truth for built-in extension ownership, canonical IDs, per-vault scoping,
//! and RPC/command/layout gating across desktop, Android, and browser WASM.

use std::collections::HashMap;

use brulion_index::VaultIndex;

use crate::protocol::{
    DestinationKind, ExtensionViewRef, PlatformKind, RpcError, UiLanguage, UiLayoutSnapshot,
};

/// Built-in extension ownership descriptor.
#[derive(Debug, Clone, Copy)]
pub struct BuiltinOwnership {
    pub ext_id: &'static str,
    pub destination: DestinationKind,
    pub layout_ids: &'static [&'static str],
    pub command_ids: &'static [&'static str],
    pub rpc_prefixes: &'static [&'static str],
}

/// Ownership table linking built-in extensions to their domain RPCs, command-palette commands,
/// navigation destinations, and layout item identifiers.
///
/// Note: `asystent` is the notebook AI assistant and does NOT gate Desktop Code Mode (`agents.*`
/// threads) so disabling the notebook assistant never breaks coding-agent workflows; on Browser
/// WASM (no local Code projects), disabling `asystent` hides the `agents` destination from menus.
pub const BUILTIN_OWNERSHIP: &[BuiltinOwnership] = &[
    BuiltinOwnership {
        ext_id: "nawyki",
        destination: DestinationKind::Habits,
        layout_ids: &["habits"],
        command_ids: &["go-habits"],
        rpc_prefixes: &["habits."],
    },
    BuiltinOwnership {
        ext_id: "fiszki",
        destination: DestinationKind::Flashcards,
        layout_ids: &["flashcards"],
        command_ids: &["go-flashcards"],
        rpc_prefixes: &["flashcards."],
    },
    BuiltinOwnership {
        ext_id: "silownia",
        destination: DestinationKind::Gym,
        layout_ids: &["gym"],
        command_ids: &["go-gym"],
        rpc_prefixes: &["gym."],
    },
];

/// Normalize legacy or alias built-in extension IDs onto the canonical Rust extension ID.
pub fn canonical_extension_id(raw: &str) -> &str {
    match raw.trim() {
        "ext-gym" | "gym" | "silownia" | "siłownia" => "silownia",
        "ext-habits" | "habits" | "nawyki" => "nawyki",
        "ext-flashcards" | "flashcards" | "fiszki" => "fiszki",
        "ext-assistant" | "assistant" | "asystent" => "asystent",
        other => other,
    }
}

/// Returns `true` when `raw` refers to one of the four built-in extensions.
pub fn is_builtin_extension_id(raw: &str) -> bool {
    matches!(
        canonical_extension_id(raw),
        "silownia" | "nawyki" | "fiszki" | "asystent"
    )
}

/// Key under which a user plugin's enablement flag is stored so enabling `wasm:Plugins/X.md` in
/// Vault A never leaks into Vault B.
pub fn scoped_user_extension_key(vault_root: Option<&str>, canonical_id: &str) -> String {
    match vault_root.map(str::trim).filter(|r| !r.is_empty()) {
        Some(root) => format!("{}::{}", root.trim_end_matches('/'), canonical_id),
        None => canonical_id.to_string(),
    }
}

/// Store an extension's enabled state cleanly (global for built-ins, vault-scoped for user
/// plugins while updating any legacy bare entry for consistency).
pub fn set_extension_enabled_state(
    enabled_map: &mut HashMap<String, bool>,
    vault_root: Option<&str>,
    raw_id: &str,
    enabled: bool,
) {
    let cid = canonical_extension_id(raw_id);
    if is_builtin_extension_id(cid) {
        enabled_map.insert(cid.to_string(), enabled);
    } else {
        let scoped = scoped_user_extension_key(vault_root, cid);
        enabled_map.insert(scoped, enabled);
        // Remove any stale unscoped key for this path so other vaults do not inherit it.
        enabled_map.remove(cid);
    }
}

/// Check whether an extension (`raw_id`) is enabled for the active vault.
pub fn is_extension_enabled_for_vault(
    enabled_map: &HashMap<String, bool>,
    vault_root: Option<&str>,
    raw_id: &str,
    index: Option<&VaultIndex>,
) -> bool {
    let trimmed = raw_id.trim();
    if trimmed.is_empty() {
        return false;
    }
    let cid = canonical_extension_id(trimmed);
    if is_builtin_extension_id(cid) {
        return enabled_map
            .get(cid)
            .or_else(|| (cid != trimmed).then(|| enabled_map.get(trimmed)).flatten())
            .copied()
            .unwrap_or(true);
    }

    // Vault-scoped lookup first for user plugins (`wasm:<path>`, `page:<path>`, `file:<path>`).
    let scoped = scoped_user_extension_key(vault_root, cid);
    if let Some(&val) = enabled_map.get(&scoped) {
        return val;
    }
    if let Some(&val) = enabled_map.get(cid) {
        return val;
    }

    if let Some(note_path) = cid
        .strip_prefix("page:")
        .or_else(|| cid.strip_prefix("wasm:"))
        .or_else(|| cid.strip_prefix("file:"))
    {
        for candidate in [
            format!("wasm:{note_path}"),
            format!("page:{note_path}"),
            format!("file:{note_path}"),
            note_path.to_string(),
        ] {
            let scoped_cand = scoped_user_extension_key(vault_root, &candidate);
            if let Some(&val) = enabled_map.get(&scoped_cand) {
                return val;
            }
            if let Some(&val) = enabled_map.get(&candidate) {
                return val;
            }
        }
        return false;
    }

    // Fallback: resolve a bare slug/title against indexed notes when available.
    if let Some(idx) = index {
        let needle = cid.to_lowercase();
        for path in idx.paths().iter() {
            let p_str = path.as_ref();
            let stem = p_str
                .rsplit('/')
                .next()
                .unwrap_or(p_str)
                .trim_end_matches(".md")
                .to_lowercase();
            let title_match = idx
                .note(p_str)
                .is_some_and(|n| n.title.to_lowercase() == needle);
            if p_str.eq_ignore_ascii_case(cid) || stem == needle || title_match {
                for candidate in [
                    format!("wasm:{p_str}"),
                    format!("page:{p_str}"),
                    p_str.to_string(),
                ] {
                    let scoped_cand = scoped_user_extension_key(vault_root, &candidate);
                    if let Some(&val) = enabled_map.get(&scoped_cand) {
                        return val;
                    }
                    if let Some(&val) = enabled_map.get(&candidate) {
                        return val;
                    }
                }
            }
        }
    }

    false
}

/// Returns the built-in extension ID required for a JSON-RPC method, if any.
pub fn required_extension_for_rpc(method: &str) -> Option<&'static str> {
    for entry in BUILTIN_OWNERSHIP {
        if entry
            .rpc_prefixes
            .iter()
            .any(|prefix| method.starts_with(prefix))
        {
            return Some(entry.ext_id);
        }
    }
    None
}

/// Returns the built-in extension ID required for a Command Palette command ID, if any.
pub fn required_extension_for_command(
    command_id: &str,
    platform: PlatformKind,
) -> Option<&'static str> {
    if command_id == "go-agents" && platform == PlatformKind::Web {
        return Some("asystent");
    }
    for entry in BUILTIN_OWNERSHIP {
        if entry.command_ids.contains(&command_id) {
            return Some(entry.ext_id);
        }
    }
    None
}

/// Returns the built-in extension ID required for a `UiLayoutSnapshot` item ID, if any.
pub fn required_extension_for_layout_id(
    layout_id: &str,
    platform: PlatformKind,
) -> Option<&'static str> {
    if layout_id == "agents" && platform == PlatformKind::Web {
        return Some("asystent");
    }
    for entry in BUILTIN_OWNERSHIP {
        if entry.layout_ids.contains(&layout_id) {
            return Some(entry.ext_id);
        }
    }
    None
}

/// Returns the built-in extension ID required for a navigation destination, if any.
pub fn required_extension_for_destination(
    destination: DestinationKind,
    platform: PlatformKind,
) -> Option<&'static str> {
    if destination == DestinationKind::Agents && platform == PlatformKind::Web {
        return Some("asystent");
    }
    for entry in BUILTIN_OWNERSHIP {
        if entry.destination == destination {
            return Some(entry.ext_id);
        }
    }
    None
}

/// Localized display title for a built-in extension (single source of truth).
pub fn builtin_extension_title(ext_id: &str, lang: UiLanguage) -> String {
    match (canonical_extension_id(ext_id), lang) {
        ("silownia", UiLanguage::Pl) => "Siłownia".to_string(),
        ("silownia", UiLanguage::En) => "Gym".to_string(),
        ("silownia", UiLanguage::De) => "Training".to_string(),
        ("nawyki", UiLanguage::Pl) => "Nawyki".to_string(),
        ("nawyki", UiLanguage::En) => "Habits".to_string(),
        ("nawyki", UiLanguage::De) => "Gewohnheiten".to_string(),
        ("fiszki", UiLanguage::Pl) => "Fiszki".to_string(),
        ("fiszki", UiLanguage::En) => "Flashcards".to_string(),
        ("fiszki", UiLanguage::De) => "Lernkarten".to_string(),
        ("asystent", UiLanguage::Pl) => "Asystent AI".to_string(),
        ("asystent", UiLanguage::En) => "AI Assistant".to_string(),
        ("asystent", UiLanguage::De) => "KI-Assistent".to_string(),
        (other, _) => other.to_string(),
    }
}

/// Zero-cost static views metadata for built-in WASM extensions, matching each plugin's compiled
/// manifest (`plugins/{silownia,nawyki,fiszki,asystent}`) in `WasmEngine::views()` sorted order.
///
/// Kept verified against live `inspect_builtin_wasm` output across `en`/`pl`/`de` by unit tests so
/// `extensions.list` returns exact built-in metadata with zero `wasmi` compilation on cold start.
pub fn builtin_extension_views(ext_id: &str, lang: UiLanguage) -> Option<Vec<ExtensionViewRef>> {
    let view = |id: &str, title: &str, icon: Option<&str>, panel: Option<&str>| ExtensionViewRef {
        id: id.to_string(),
        title: title.to_string(),
        icon: icon.map(str::to_string),
        panel: panel.map(str::to_string),
    };
    let views = match canonical_extension_id(ext_id) {
        "silownia" => {
            let (catalog, volume, weight) = match lang {
                UiLanguage::Pl => (
                    "Siłownia: katalog ćwiczeń",
                    "Siłownia: objętość tygodniowa",
                    "Siłownia: masa ciała",
                ),
                UiLanguage::En => (
                    "Gym: exercise catalog",
                    "Gym: weekly volume",
                    "Gym: body weight",
                ),
                UiLanguage::De => (
                    "Training: Übungskatalog",
                    "Training: Wochenvolumen",
                    "Training: Körpergewicht",
                ),
            };
            vec![
                view("catalog", catalog, Some("search"), None),
                view("exercise", "exercise", None, None),
                view("progress", "progress", None, None),
                view("today", "today", None, None),
                view("volume", volume, Some("chart-column"), None),
                view("weight", weight, Some("weight"), None),
            ]
        }
        "nawyki" => {
            let dzien = match lang {
                UiLanguage::Pl => "Nawyki dnia",
                UiLanguage::En => "The day's habits",
                UiLanguage::De => "Gewohnheiten des Tages",
            };
            vec![
                view("dzien", dzien, Some("flame"), Some("journal")),
                view("month", "month", Some("flame"), None),
            ]
        }
        "fiszki" => vec![
            view("decks", "decks", Some("layers"), None),
            view("notes", "notes", Some("file-text"), None),
            view("review", "review", Some("layers"), None),
            view("stats", "stats", Some("chart-column"), None),
        ],
        _ => Vec::new(),
    };
    (!views.is_empty()).then_some(views)
}

/// Structured `extension_disabled` RPC error when a caller invokes an RPC belonging to a disabled
/// extension.
pub fn extension_disabled_error(ext_id: &str, lang: UiLanguage) -> RpcError {
    let title = builtin_extension_title(ext_id, lang);
    let msg = match lang {
        UiLanguage::Pl => format!("Rozszerzenie {title} jest wyłączone."),
        UiLanguage::De => format!("Erweiterung {title} ist deaktiviert."),
        UiLanguage::En => format!("Extension {title} is disabled."),
    };
    RpcError::new("extension_disabled", msg)
}

/// Filter disabled extension destinations out of a resolved [`UiLayoutSnapshot`] without modifying
/// the user's persisted layout DSL text.
pub fn filter_layout_for_extensions(
    layout: &mut UiLayoutSnapshot,
    enabled_map: &HashMap<String, bool>,
    vault_root: Option<&str>,
    platform: PlatformKind,
) {
    layout.rail_items.retain(|item| {
        required_extension_for_layout_id(&item.id, platform).is_none_or(|ext_id| {
            is_extension_enabled_for_vault(enabled_map, vault_root, ext_id, None)
        })
    });
    layout.bottom_nav_tabs.retain(|id| {
        required_extension_for_layout_id(id, platform).is_none_or(|ext_id| {
            is_extension_enabled_for_vault(enabled_map, vault_root, ext_id, None)
        })
    });
}
