//! Typed JSON-RPC error, event, and method catalog re-exported from [`brulion_app_shell`].
//!
//! Pure Rust (no Tauri dependency), so [`crate::backend::AppBackend`] can be unit-tested directly
//! without starting a webview or Tauri runtime.

#![forbid(unsafe_code)]

pub use brulion_app_shell::{RPC_METHODS, RpcError, ShellEvent};

/// Tauri event name on which the backend emits [`ShellEvent`] payloads to the webview.
///
/// Kept as a string literal so `config_tests` can statically verify every `emit(SHELL_EVENT, ...)`
/// call in `src-tauri/src`; verified equal to [`brulion_app_host::SHELL_EVENT_CHANNEL`] in tests.
pub const SHELL_EVENT: &str = "brulion:event";

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_app_shell::VaultChangeReason;
    use serde_json::json;

    #[test]
    fn shell_event_matches_host_channel() {
        assert_eq!(SHELL_EVENT, brulion_app_host::SHELL_EVENT_CHANNEL);
    }

    #[test]
    fn rpc_error_serializes_with_camel_case_code_and_message() {
        let e = RpcError::vault_not_open();
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            json!({
                "code": "vault_not_open",
                "message": "No vault is currently open"
            })
        );
    }

    #[test]
    fn shell_event_serializes_with_protocol_type_tag() {
        let ev = ShellEvent::VaultChanged {
            vault_path: "/vault".to_owned(),
            reason: VaultChangeReason::Pages,
        };
        assert_eq!(
            serde_json::to_value(&ev).unwrap(),
            json!({
                "type": "vault.changed",
                "vaultPath": "/vault",
                "reason": "pages"
            })
        );
    }

    #[test]
    fn rpc_methods_catalog_reexports_all_243_methods() {
        assert_eq!(RPC_METHODS.len(), 243);
        assert!(RPC_METHODS.contains(&"runtime.inspect"));
        assert!(RPC_METHODS.contains(&"plugin.docs.list"));
        assert!(RPC_METHODS.contains(&"plugin.docs.read"));
        assert!(RPC_METHODS.contains(&"plugins.profile.get"));
        assert!(RPC_METHODS.contains(&"plugins.profile.setDeviceOverride"));
        assert!(RPC_METHODS.contains(&"plugins.toolsets.set"));
        assert!(RPC_METHODS.contains(&"agents.presets.list"));
        assert!(RPC_METHODS.contains(&"agents.presets.save"));
        assert!(RPC_METHODS.contains(&"agents.presets.delete"));
        assert!(RPC_METHODS.contains(&"flashcards.undo"));
        assert!(RPC_METHODS.contains(&"spell.checkBatch"));
        assert!(RPC_METHODS.contains(&"editor.pasteHtml"));
        assert!(RPC_METHODS.contains(&"spell.suggest"));
        assert!(RPC_METHODS.contains(&"reminders.snooze"));
        assert!(RPC_METHODS.contains(&"reminders.dismissMissed"));
        assert!(RPC_METHODS.contains(&"folder.create"));
        assert!(RPC_METHODS.contains(&"page.move"));
        assert!(RPC_METHODS.contains(&"page.followLink"));
        assert!(RPC_METHODS.contains(&"app.bootstrap"));
        assert!(RPC_METHODS.contains(&"vault.delete"));
        assert!(RPC_METHODS.contains(&"vault.openDocs"));
        assert!(RPC_METHODS.contains(&"page.richBlocks"));
        assert!(RPC_METHODS.contains(&"editor.command"));
        assert!(RPC_METHODS.contains(&"backups.create"));
        assert!(RPC_METHODS.contains(&"backups.restore"));
        assert!(RPC_METHODS.contains(&"io.exportPlan"));
        assert!(RPC_METHODS.contains(&"flashcards.due"));
        assert!(RPC_METHODS.contains(&"notifications.markAllRead"));
        assert!(RPC_METHODS.contains(&"trash.list"));
        assert!(RPC_METHODS.contains(&"history.restore"));
        assert!(RPC_METHODS.contains(&"cleanup.scan"));
        assert!(RPC_METHODS.contains(&"periodic.open"));
        assert!(RPC_METHODS.contains(&"templates.createPage"));
        assert!(RPC_METHODS.contains(&"templates.insert"));
        assert!(RPC_METHODS.contains(&"stats.summary"));
        assert!(RPC_METHODS.contains(&"page.qr"));
        assert!(RPC_METHODS.contains(&"lock.configure"));
        assert!(RPC_METHODS.contains(&"lock.activity"));
        assert!(RPC_METHODS.contains(&"encryption.status"));
        assert!(RPC_METHODS.contains(&"encryption.unlockNote"));
        assert!(RPC_METHODS.contains(&"encryption.lockNote"));
        assert!(RPC_METHODS.contains(&"encryption.encryptNote"));
        assert!(RPC_METHODS.contains(&"encryption.decryptNotePermanently"));
        assert!(RPC_METHODS.contains(&"encryption.encryptInline"));
        assert!(RPC_METHODS.contains(&"encryption.decryptInline"));
        assert!(RPC_METHODS.contains(&"dates.parse"));
        assert!(RPC_METHODS.contains(&"vim.feed"));
        assert!(RPC_METHODS.contains(&"vim.reset"));
        assert!(RPC_METHODS.contains(&"comments.list"));
        assert!(RPC_METHODS.contains(&"comments.add"));
        assert!(RPC_METHODS.contains(&"comments.resolve"));
        assert!(RPC_METHODS.contains(&"comments.delete"));
        assert!(RPC_METHODS.contains(&"themes.list"));
        assert!(RPC_METHODS.contains(&"themes.apply"));
        assert!(RPC_METHODS.contains(&"drawing.list"));
        assert!(RPC_METHODS.contains(&"drawing.read"));
        assert!(RPC_METHODS.contains(&"drawing.save"));
        assert!(RPC_METHODS.contains(&"drawing.importExcalidraw"));
        for method in [
            "canvas.list",
            "bases.list",
            "bases.evaluate",
            "bases.save",
            "bases.saveCells",
            "properties.list",
            "properties.manage",
            "bookmarks.list",
            "bookmarks.save",
            "page.merge",
            "page.extract",
            "page.createUnique",
            "page.random",
            "page.linkMention",
            "page.saveAttachment",
            "snippets.list",
            "snippets.save",
            "snippets.toggle",
            "snippets.delete",
            "hotkeys.list",
            "hotkeys.set",
            "workspaces.list",
            "workspaces.save",
            "graph.saveConfig",
            "format.convert",
            "tabs.pin",
            "tasks.update",
            "tasks.timeSummary",
            "tasks.savedQueries",
            "tasks.saveQuery",
            "tasks.deleteQuery",
            "habits.create",
            "habits.update",
            "habits.delete",
            "habits.log",
            "flashcards.stats",
            "flashcards.getSettings",
            "flashcards.saveSettings",
            "flashcards.fitFsrs",
            "gym.summary",
            "gym.logSet",
            "gym.startPlan",
            "gym.toggleExercise",
            "gym.logWeight",
            "backups.saveConfig",
            "backups.delete",
            "backups.runScheduled",
            "backups.restoreFromFile",
            "qr.encode",
            "qr.receive",
            "io.analyzeCsv",
            "io.importFiles",
            "io.exportPage",
            "agents.fork",
            "agents.rename",
            "agents.delete",
            "agents.recordTurn",
            "plugins.profile.get",
            "plugins.profile.setDeviceOverride",
            "plugins.toolsets.set",
            "agents.presets.list",
            "agents.presets.save",
            "agents.presets.delete",
        ] {
            assert!(RPC_METHODS.contains(&method), "missing {method}");
        }
    }
}
