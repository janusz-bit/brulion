//! Keeping a [`VaultIndex`] up to date with the vault's changes (`Notebook::applyChanges` and
//! `indexFile`): what the app's Workspace and the headless [`crate::Notebook`] both do with
//! `Vault::changed`.

use brulion_index::{Links, VaultIndex, reads_text};
use brulion_util::paths;
use brulion_vault::{ChangeType, Vault, VaultChange, VaultEvent};

use crate::support::dialect_config;

/// Reads `path` into the index (notes and canvases by their text, attachments by their path).
pub fn index_file(vault: &mut Vault, index: &mut VaultIndex, path: &str) {
    if paths::is_ignored(path) {
        return;
    }
    if reads_text(path) {
        // Notes and canvases.
        if let Some(content) = vault.read_text(path) {
            index.update(path, &content);
        }
    } else {
        index.update(path, ""); // attachments are remembered by path
    }
}

/// Applies the vault's `changes` to `index`, in one batch.
pub fn apply_changes(vault: &mut Vault, index: &mut VaultIndex, changes: &[VaultChange]) {
    index.begin_batch(Links::Now);
    for c in changes {
        match c.kind {
            ChangeType::Created | ChangeType::Modified => index_file(vault, index, &c.path),
            ChangeType::Deleted => index.remove(&c.path),
            ChangeType::Renamed => {
                let content = if reads_text(&c.path) {
                    vault.read_text(&c.path).unwrap_or_default()
                } else {
                    String::new()
                };
                if paths::is_ignored(&c.path) {
                    index.remove(&c.old_path);
                } else {
                    index.rename(&c.old_path, &c.path, &content);
                }
            }
        }
    }
    index.end_batch(Links::Now);
}

/// What the vault's events (`Vault::take_events`, taken after a call) do to the index: the
/// changes are applied, a changed config set. The other events (timers, scan status) are the
/// host's and are returned.
pub fn follow_events(
    vault: &mut Vault,
    index: &mut VaultIndex,
    events: Vec<VaultEvent>,
) -> Vec<VaultEvent> {
    let mut rest = Vec::new();
    for event in events {
        match event {
            VaultEvent::Changed { changes, .. } => apply_changes(vault, index, &changes),
            VaultEvent::ConfigChanged => index.set_config(dialect_config(vault.config())),
            other => rest.push(other),
        }
    }
    rest
}
