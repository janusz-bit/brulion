//! Platform-neutral host directory configuration (`config_dir`, `data_dir`, `default_vault_dir`).

#![forbid(unsafe_code)]

use std::path::PathBuf;

use brulion_app_shell::DeviceStateConfig;

use crate::paths::vault_state_path;

/// Host-supplied directories used by [`crate::HostRuntime`] without coupling to Tauri's `PathResolver`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostDirectories {
    /// Directory storing `shell-state.json` (e.g., XDG config dir / macOS Application Support /
    /// Android `Context.getDataDir()`).
    pub config_dir: Option<PathBuf>,
    /// Directory storing device-local notebook state (sync bookkeeping, version history, index
    /// cache, local store).
    pub data_dir: Option<PathBuf>,
    /// Suggested default notebook folder presented when creating a first vault.
    pub default_vault_dir: Option<PathBuf>,
}

impl HostDirectories {
    /// Creates an ephemeral directory set (no persistence paths; useful for tests and memory-only
    /// sessions).
    pub fn ephemeral() -> Self {
        Self::default()
    }

    /// Creates a directory set rooted at `config_dir` and `data_dir`.
    pub fn new(
        config_dir: Option<PathBuf>,
        data_dir: Option<PathBuf>,
        default_vault_dir: Option<PathBuf>,
    ) -> Self {
        Self {
            config_dir,
            data_dir,
            default_vault_dir,
        }
    }

    /// Path to `shell-state.json`, preferring `config_dir` and falling back to `data_dir`.
    pub fn state_file_path(&self) -> Option<PathBuf> {
        self.config_dir
            .as_deref()
            .or(self.data_dir.as_deref())
            .map(vault_state_path)
    }

    /// Device-local state root passed to [`brulion_app_shell::ShellConfig`], preferring `data_dir`
    /// and falling back to `config_dir`.
    pub fn device_state_config(&self) -> Option<DeviceStateConfig> {
        let root = self.data_dir.as_deref().or(self.config_dir.as_deref())?;
        let text = root.to_string_lossy();
        if text.is_empty() {
            return None;
        }
        Some(DeviceStateConfig::in_app_data(text.into_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::VAULT_STATE_FILE;

    #[test]
    fn directories_resolve_state_and_device_roots_with_fallbacks() {
        let ephemeral = HostDirectories::ephemeral();
        assert!(ephemeral.state_file_path().is_none());
        assert!(ephemeral.device_state_config().is_none());

        let both = HostDirectories::new(
            Some(PathBuf::from("/cfg/brulion")),
            Some(PathBuf::from("/data/brulion")),
            Some(PathBuf::from("/home/user/Brulion")),
        );
        assert_eq!(
            both.state_file_path(),
            Some(PathBuf::from("/cfg/brulion").join(VAULT_STATE_FILE))
        );
        assert_eq!(
            both.device_state_config().map(|c| c.app_data_dir),
            Some("/data/brulion".to_owned())
        );

        let data_only = HostDirectories::new(None, Some(PathBuf::from("/data/only")), None);
        assert_eq!(
            data_only.state_file_path(),
            Some(PathBuf::from("/data/only").join(VAULT_STATE_FILE))
        );

        let cfg_only = HostDirectories::new(Some(PathBuf::from("/cfg/only")), None, None);
        assert_eq!(
            cfg_only.device_state_config().map(|c| c.app_data_dir),
            Some("/cfg/only".to_owned())
        );
    }
}
