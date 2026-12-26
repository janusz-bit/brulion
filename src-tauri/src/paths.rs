//! Vault path safety, `shell-state.json` persistence, and shared host DTOs re-exported from
//! [`brulion_app_host::paths`].
//!
//! Extracted into the Tauri-independent `brulion-app-host` crate so Tauri v2 and future native
//! platform shells share one canonical path-jail and persisted-state implementation.

#![forbid(unsafe_code)]

pub use brulion_app_host::paths::*;

#[cfg(test)]
mod tauri_integration_tests {
    use super::*;

    #[test]
    fn saving_the_rules_leaves_the_server_sections_as_they_are_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault_state_path(dir.path());

        // The automation engine loads its copy at start…
        let mut engine = crate::automation::AutomationState::with_state_path(Some(path.clone()));
        // …then the services supervisor stores the servers the user set up…
        let mut services_copy = load_automation_state(&path);
        services_copy.mcp_server = PersistedMcpServerConfig {
            enabled: true,
            port: 39_500,
            public_url: "https://notatki.example.com".into(),
            read_only: false,
            password: "hasło-mcp-ąćę-sekret".into(),
        };
        services_copy.hook_server = PersistedHookServerConfig {
            enabled: true,
            port: 39_501,
            token: "hook-token-zażółć-sekret".into(),
            ..PersistedHookServerConfig::default()
        };
        save_automation_state(&path, &services_copy).unwrap();
        // …and the engine saves a rule change from its own, older copy.
        assert_eq!(engine.set_uri_policy("off").unwrap(), "off");

        let reloaded = load_automation_state(&path);
        assert_eq!(reloaded.uri_policy, "off");
        assert!(reloaded.mcp_server.enabled, "{:?}", reloaded.mcp_server);
        assert_eq!(reloaded.mcp_server.password, "hasło-mcp-ąćę-sekret");
        assert!(reloaded.hook_server.enabled, "{:?}", reloaded.hook_server);
        assert_eq!(reloaded.hook_server.token, "hook-token-zażółć-sekret");
    }
}
