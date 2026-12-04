//! `.brulion/config.json` — the vault settings shared between devices (`vaultconfig.h`).

use crate::types::VaultPath;

/// ".brulion/config.json" — the vault path of the settings file.
pub const VAULT_CONFIG_PATH: &str = ".brulion/config.json";
/// ".brulion/dictionary.txt" — the notebook's personal dictionary.
pub const VAULT_DICTIONARY_PATH: &str = ".brulion/dictionary.txt";
/// ".brulion/comments" — the folder of a shared notebook's comments, one file each.
pub const COMMENTS_FOLDER: &str = ".brulion/comments";

/// The files of the settings folder a notebook tracks and syncs: its settings and its dictionary.
pub const NOTEBOOK_SETTINGS_FILES: [&str; 2] = [VAULT_CONFIG_PATH, VAULT_DICTIONARY_PATH];

pub fn is_notebook_settings_file(path: &str) -> bool {
    NOTEBOOK_SETTINGS_FILES.contains(&path)
}

/// The comments folder or a `.md` file right in it.
pub fn is_comment_path(path: &str) -> bool {
    if path == COMMENTS_FOLDER {
        return true;
    }
    let prefix = ".brulion/comments/";
    path.len() > prefix.len() + 3
        && path.starts_with(prefix)
        && path.ends_with(".md")
        && !path[prefix.len()..].contains('/')
}

#[allow(dead_code)]
fn _vault_path(_: &VaultPath) {}

// ---- STUB (replaced by fork A's port) ----
use brulion_qtjson::Object;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct VaultConfig {
    pub journals_folder: String,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedVaultConfig {
    pub config: VaultConfig,
    pub raw: Object,
    pub warnings: Vec<String>,
}

pub fn parse_vault_config(_json: &[u8]) -> ParsedVaultConfig {
    ParsedVaultConfig::default()
}

pub fn serialize_vault_config(_config: &VaultConfig, _raw: &Object) -> Vec<u8> {
    b"{\n}\n".to_vec()
}

pub fn same_vault_config(a: &VaultConfig, b: &VaultConfig) -> bool {
    a == b
}
