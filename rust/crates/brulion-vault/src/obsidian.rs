//! STUB (replaced by fork A's port).
use crate::config::VaultConfig;
pub const OBSIDIAN_DAILY_NOTES_PATH: &str = ".obsidian/daily-notes.json";
pub const OBSIDIAN_APP_PATH: &str = ".obsidian/app.json";
pub const OBSIDIAN_TEMPLATES_PATH: &str = ".obsidian/templates.json";
pub const OBSIDIAN_CORE_PLUGINS_PATH: &str = ".obsidian/core-plugins.json";
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObsidianVaultFiles {
    pub daily_notes: Option<Vec<u8>>,
    pub app: Option<Vec<u8>>,
    pub templates: Option<Vec<u8>>,
    pub core_plugins: Option<Vec<u8>>,
}
#[derive(Debug, Clone, Default)]
pub struct ObsidianAdoption {
    pub config: VaultConfig,
    pub adopted_keys: Vec<String>,
    pub warnings: Vec<String>,
}
pub fn adopt_obsidian_settings(
    _f: &ObsidianVaultFiles,
    _t: &[String],
    base: &VaultConfig,
) -> ObsidianAdoption {
    ObsidianAdoption {
        config: base.clone(),
        ..Default::default()
    }
}
pub fn obsidian_adoption_depends_on(_path: &str, _base: &VaultConfig) -> bool {
    false
}
