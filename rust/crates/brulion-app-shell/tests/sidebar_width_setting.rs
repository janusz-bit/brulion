//! Device-local `sidebarWidth` setting tests: default, clamping, persistence across restart,
//! exclusion from notebook `.brulion/config.json`, and extension restriction.

use std::sync::Arc;

use brulion_app_shell::{
    AppSettingsSnapshot, AppShell, DEFAULT_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH,
    ShellConfig,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use serde_json::json;

fn make_shell_with_fs(fs: Arc<MemFs>) -> AppShell {
    let dt = jiff::civil::date(2026, 12, 30).at(12, 0, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_798_632_000_000));
    AppShell::new(fs, clock, ShellConfig::default())
}

fn settings_get(shell: &mut AppShell) -> AppSettingsSnapshot {
    serde_json::from_value(shell.handle_rpc("settings.get", json!({})).unwrap()).unwrap()
}

#[test]
fn default_snapshot_uses_248_px_sidebar_width() {
    assert_eq!(DEFAULT_SIDEBAR_WIDTH, 248);
    assert_eq!(MIN_SIDEBAR_WIDTH, 200);
    assert_eq!(MAX_SIDEBAR_WIDTH, 420);
    assert_eq!(AppSettingsSnapshot::default().sidebar_width, 248);
}

#[test]
fn legacy_snapshot_without_sidebar_width_defaults_to_248() {
    let mut raw = serde_json::to_value(AppSettingsSnapshot::default()).unwrap();
    raw.as_object_mut().unwrap().remove("sidebarWidth");
    let restored: AppSettingsSnapshot = serde_json::from_value(raw).unwrap();
    assert_eq!(restored.sidebar_width, 248);
}

#[test]
fn sidebar_width_clamps_round_trips_and_stays_out_of_vault_config() {
    let fs = Arc::new(MemFs::new());
    assert!(fs.create_dir("/vault"));
    let mut shell = make_shell_with_fs(Arc::clone(&fs));
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .unwrap();

    assert_eq!(settings_get(&mut shell).sidebar_width, 248);

    // Below minimum clamps to 200.
    let low: AppSettingsSnapshot = serde_json::from_value(
        shell
            .handle_rpc("settings.set", json!({ "patch": { "sidebarWidth": 120 } }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(low.sidebar_width, 200);

    // Above maximum clamps to 420.
    let high: AppSettingsSnapshot = serde_json::from_value(
        shell
            .handle_rpc("settings.set", json!({ "patch": { "sidebarWidth": 900 } }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(high.sidebar_width, 420);

    // In-range value persists cleanly across restart.
    let mid: AppSettingsSnapshot = serde_json::from_value(
        shell
            .handle_rpc("settings.set", json!({ "patch": { "sidebarWidth": 312 } }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(mid.sidebar_width, 312);

    let persisted = serde_json::to_string(&shell.settings_snapshot()).unwrap();
    assert!(persisted.contains("\"sidebarWidth\":312"));

    // Must never leak into synced notebook config.json.
    if let Ok(Some(config_bytes)) = fs.read("/vault/.brulion/config.json", 1 << 20) {
        let config_text = String::from_utf8_lossy(&config_bytes);
        assert!(
            !config_text.contains("sidebarWidth") && !config_text.contains("sidebar_width"),
            "sidebarWidth must remain device-local, found in .brulion/config.json: {config_text}"
        );
    }

    // Reopening a fresh shell and restoring the persisted snapshot preserves 312.
    let mut reopened = make_shell_with_fs(Arc::clone(&fs));
    assert_eq!(settings_get(&mut reopened).sidebar_width, 248);
    reopened
        .restore_settings_snapshot(serde_json::from_str(&persisted).unwrap())
        .unwrap();
    assert_eq!(settings_get(&mut reopened).sidebar_width, 312);

    // Out-of-range values restored from a tampered snapshot are also clamped.
    let tampered = AppSettingsSnapshot {
        sidebar_width: 999,
        ..AppSettingsSnapshot::default()
    };
    reopened.restore_settings_snapshot(tampered).unwrap();
    assert_eq!(settings_get(&mut reopened).sidebar_width, 420);

    let tampered_low = AppSettingsSnapshot {
        sidebar_width: 40,
        ..AppSettingsSnapshot::default()
    };
    reopened.restore_settings_snapshot(tampered_low).unwrap();
    assert_eq!(settings_get(&mut reopened).sidebar_width, 200);
}
