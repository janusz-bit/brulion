//! Small helpers the modules share.

use brulion_dates::{Weekday, weekday_of};
use brulion_markdown::VaultConfig as DialectConfig;
use brulion_vault::Vault;
use brulion_vault::config::VaultConfig;

/// `QString::trimmed()`: the same set as `str::trim` (Unicode White_Space is `QChar::isSpace`).
pub(crate) fn trimmed(s: &str) -> &str {
    s.trim_matches(brulion_util::unicode::is_space)
}

/// `QFileInfo::exists(vault.absolutePath(path))`: the file is on disk, listed by the vault or not.
pub(crate) fn on_disk(vault: &Vault, path: &str) -> bool {
    vault
        .fs()
        .metadata(&vault.absolute_path(path))
        .is_some_and(|m| m.exists())
}

/// The settings the Markdown dialect reads (`brulion_markdown::VaultConfig`), from the notebook's
/// full settings: in the C++ one type, here two (the dialect crate sits below the vault).
pub fn dialect_config(config: &VaultConfig) -> DialectConfig {
    DialectConfig {
        journals_folder: config.journals_folder.clone(),
        journal_file_format: config.journal_file_format.clone(),
        default_reminder_time: config.default_reminder_time,
        week_starts_on: weekday_of(i32::from(config.week_starts_on)).unwrap_or(Weekday::Monday),
        journal_mode: config.journal_mode,
        page_mode: config.page_mode,
    }
}
