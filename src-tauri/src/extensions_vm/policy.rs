//! Device approval, enablement switches, module gating, and extension file parsing.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::rc::Rc;

use brulion_extensions::notebookhost::ModuleAllowedFn;
use brulion_extensions::pageextension::is_extension_page;
use brulion_index::{Links, VaultIndex, reads_text};
use brulion_text::fold_key;
use brulion_util::paths as vault_paths;
use brulion_vault::Vault;
use serde::Deserialize;
use serde_json::Value as JsonValue;

use super::EnabledMap;

// ---------------------------------------------------------------------------
// Which code may run: the switches and the approvals of this device
// ---------------------------------------------------------------------------

/// The approvals of this device, kept in the notebook's own folder by `brulion-app-shell`
/// (`extensions.approveVersion`): `{ "approvals": { "<path or id>": { "hash": … } } }`.
pub(super) const EXT_APPROVALS_REL: &str = ".brulion/ext-approvals.json";

/// Where `extensions.saveSource` keeps a built-in's edited source: `<id>.luau` in it.
pub(super) const EXT_OVERRIDE_DIR_REL: &str = ".brulion/extensions";

/// The most an approvals file or an edited source may take (as `brulion-app-shell` reads them).
pub(super) const MAX_POLICY_FILE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Default, Deserialize)]
pub(super) struct ApprovalsFile {
    /// By path or id; an entry that is not understood approves nothing, the others stay.
    #[serde(default)]
    pub(super) approvals: BTreeMap<String, JsonValue>,
}

/// The digest an approval is kept by: `brulion-app-shell`'s `source_fingerprint` (two 64-bit
/// FNV-1a passes over the file's text, as 32 hex digits). The two must stay the same function.
pub(super) fn source_fingerprint(source: &str) -> String {
    brulion_app_shell::source_fingerprint(source)
}

pub(super) fn is_text_and_companion_approved(
    approvals: &BTreeMap<String, String>,
    id: &str,
    path: &str,
    text: &str,
    companion_wasm: Option<&[u8]>,
) -> bool {
    let digest = brulion_app_shell::approval_fingerprint_bytes(text, companion_wasm);
    [path, id]
        .into_iter()
        .any(|key| approvals.get(key).is_some_and(|hash| *hash == digest))
}

pub(super) fn read_policy_file(vault_root: &str, rel: &str) -> Option<Vec<u8>> {
    let full = Path::new(vault_root).join(rel);
    let meta = fs::metadata(&full).ok()?;
    if !meta.is_file() || meta.len() > MAX_POLICY_FILE_BYTES {
        return None;
    }
    fs::read(&full).ok()
}

/// The approved digests by path or id; a missing or broken file approves nothing.
pub(super) fn parse_approvals(raw: &[u8]) -> BTreeMap<String, String> {
    serde_json::from_slice::<ApprovalsFile>(raw)
        .map(|file| {
            file.approvals
                .into_iter()
                .filter_map(|(key, entry)| {
                    let hash = entry.get("hash")?.as_str()?;
                    // `brulion-app-shell` lists one without it as not approved.
                    entry.get("source")?.as_str()?;
                    (!hash.is_empty()).then(|| (key, hash.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether `text` — the whole file at `path`, as `brulion-app-shell` reads it — is the version
/// approved on this device.
pub(super) fn is_text_approved(
    approvals: &BTreeMap<String, String>,
    id: &str,
    path: &str,
    text: &str,
) -> bool {
    let digest = source_fingerprint(text);
    [path, id]
        .into_iter()
        .any(|key| approvals.get(key).is_some_and(|hash| *hash == digest))
}

pub(super) fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// A built-in is on unless it was switched off.
pub(super) fn builtin_enabled(enabled_map: &EnabledMap, id: &str) -> bool {
    brulion_app_shell::ext_registry::is_extension_enabled_for_vault(enabled_map, None, id, None)
}

/// Code from the notebook is off unless it was switched on for this notebook: by its
/// vault-scoped id (`<vault_root>::<id>`), bare id, or path under another kind's prefix.
pub(super) fn vault_code_enabled(
    enabled_map: &EnabledMap,
    vault_root: &str,
    id: &str,
    path: &str,
) -> bool {
    let candidates = [
        id.to_owned(),
        format!("page:{path}"),
        format!("wasm:{path}"),
        format!("file:{path}"),
        path.to_owned(),
    ];
    for key in &candidates {
        let scoped = format!("{vault_root}::{key}");
        if let Some(on) = enabled_map.get(&scoped) {
            return *on;
        }
    }
    for key in &candidates {
        if let Some(on) = enabled_map.get(key) {
            return *on;
        }
    }
    false
}

/// The names `brulion-app-shell` also takes for the built-ins.
pub(super) fn canonical_ext_id(raw: &str) -> &str {
    brulion_app_shell::ext_registry::canonical_extension_id(raw)
}

/// `brulion.require`'s gate: a module page runs only in the version approved on this device.
/// Checks the exact `content` already loaded by `NotebookHost::module` (never stale in-memory
/// `index` text and never re-reading disk a second time / TOCTOU), accepting both `<path>` and
/// `page:<path>` approval keys (including approvals recorded with a leading UTF-8 BOM stripped
/// when `Vault::read_text` decoded the page).
pub(super) fn module_gate(vault_root: String) -> ModuleAllowedFn {
    Rc::new(move |path: &str, _code_hash: &str, content: &str| {
        let approvals = read_policy_file(&vault_root, EXT_APPROVALS_REL)
            .map(|raw| parse_approvals(&raw))
            .unwrap_or_default();
        let page_key = format!("page:{path}");
        let approved = is_text_approved(&approvals, &page_key, path, content)
            || (!content.starts_with('\u{feff}')
                && is_text_approved(&approvals, &page_key, path, &format!("\u{feff}{content}")));
        if approved {
            String::new()
        } else {
            "waits for approval on this device".to_owned()
        }
    })
}

/// Outcome of checking a WASM plugin note (and any companion `.wasm` binary) against switches
/// and device approval.
pub(super) enum WasmCodeApproval {
    Off,
    Approval,
    Blocked(String),
    Running { companion_bytes: Option<Vec<u8>> },
}

/// Why an extension may not be called.
pub(super) struct Denied {
    /// "off" | "approval" | "blocked" | "unknown" | "error".
    pub(super) state: &'static str,
    pub(super) message: String,
}

pub(super) fn is_property_extension_page(note: &brulion_index::ParsedNote) -> bool {
    if is_extension_page(note) {
        return true;
    }
    for map in [&note.properties, &note.frontmatter] {
        for (k, v) in map {
            if k.eq_ignore_ascii_case("extension") || k.eq_ignore_ascii_case("rozszerzenie") {
                let text = v.to_qstring();
                let trimmed = text.trim();
                if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("false") && trimmed != "0" {
                    return true;
                }
            }
        }
    }
    false
}

pub(super) fn parse_luau_file_permissions(source: &str) -> Vec<String> {
    let mut perms = Vec::new();
    for line in source.lines().take(20) {
        let trimmed = line.trim();
        let Some(comment) = trimmed.strip_prefix("--") else {
            continue;
        };
        let body = comment.trim();
        let rest = body
            .strip_prefix("permissions:")
            .or_else(|| body.strip_prefix("uprawnienia:"));
        if let Some(words) = rest {
            for word in words.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
                let folded = fold_key(word);
                let mapped = match folded.as_str() {
                    "write" | "zapis" | "pisanie" => Some("write"),
                    "ai" | "si" => Some("ai"),
                    "app" | "aplikacja" => Some("app"),
                    _ => None,
                };
                if let Some(p) = mapped
                    && !perms.iter().any(|existing| existing == p)
                {
                    perms.push(p.to_owned());
                }
            }
        }
    }
    perms.sort();
    perms
}

pub(super) fn parse_luau_file_description(source: &str) -> String {
    for line in source.lines().take(12) {
        let trimmed = line.trim();
        let Some(comment) = trimmed.strip_prefix("--") else {
            continue;
        };
        let body = comment.trim();
        if let Some(desc) = body
            .strip_prefix("description:")
            .or_else(|| body.strip_prefix("opis:"))
        {
            let clean = desc.trim();
            if !clean.is_empty() {
                return clean.to_owned();
            }
        }
    }
    String::new()
}

/// Brings the index up to the files on disk; `true` when a note was added, changed or removed.
pub(super) fn index_vault_files(vault: &mut Vault, index: &mut VaultIndex) -> bool {
    let all_files = vault.files();
    let mut active_paths: HashSet<String> = HashSet::with_capacity(all_files.len());
    let mut changed = false;
    index.begin_batch(Links::AtEnd);
    for stat in &all_files {
        if stat.is_dir
            || vault_paths::is_ignored(&stat.path)
            || vault_paths::is_conflict_copy(&stat.path)
        {
            continue;
        }
        active_paths.insert(stat.path.clone());
        if reads_text(&stat.path) {
            let text = vault.read_text(&stat.path).unwrap_or_default();
            let unchanged = index
                .content(&stat.path)
                .is_some_and(|existing| existing.as_ref() == text.as_str());
            if !unchanged {
                index.update(&stat.path, &text);
                changed = true;
            }
        } else if !index.contains(&stat.path) {
            index.update(&stat.path, "");
            changed = true;
        }
    }
    let existing_paths: Vec<String> = index
        .paths()
        .iter()
        .map(|p| p.as_ref().to_owned())
        .collect();
    for path in existing_paths {
        if !active_paths.contains(&path) {
            index.remove(&path);
            changed = true;
        }
    }
    index.end_batch(Links::AtEnd);
    changed
}
