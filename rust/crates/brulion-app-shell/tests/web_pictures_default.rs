//! Remote web pictures are off until the user turns them on (docs/SYNTAX.md §2): a fresh profile
//! must not contact external servers when a synced or imported note embeds `https://` pictures.

use std::sync::Arc;

use brulion_app_shell::{AppSettingsSnapshot, AppShell, ShellConfig};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::json;

fn make_shell() -> AppShell {
    let fs = Arc::new(MemFs::new());
    let dt = jiff::civil::date(2026, 12, 14).at(9, 30, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_797_240_600_000));
    AppShell::new(fs, clock, ShellConfig::default())
}

fn settings_get(shell: &mut AppShell) -> AppSettingsSnapshot {
    serde_json::from_value(shell.handle_rpc("settings.get", json!({})).unwrap()).unwrap()
}

#[test]
fn default_snapshot_keeps_web_pictures_off() {
    assert!(!AppSettingsSnapshot::default().web_pictures_shown);
}

#[test]
fn fresh_shell_reports_web_pictures_off() {
    let mut shell = make_shell();
    assert!(!settings_get(&mut shell).web_pictures_shown);
    let raw = shell.handle_rpc("settings.get", json!({})).unwrap();
    assert_eq!(raw["webPicturesShown"], json!(false));
}

#[test]
fn persisted_snapshot_without_the_field_keeps_web_pictures_off() {
    // A persisted profile written before the field existed has no `webPicturesShown`: it must
    // not silently turn the consent gate on.
    let mut raw = serde_json::to_value(AppSettingsSnapshot::default()).unwrap();
    raw.as_object_mut().unwrap().remove("webPicturesShown");
    let restored: AppSettingsSnapshot = serde_json::from_value(raw).unwrap();
    assert!(!restored.web_pictures_shown);
}

#[test]
fn turning_web_pictures_on_survives_a_reopen() {
    let mut shell = make_shell();
    let updated: AppSettingsSnapshot = serde_json::from_value(
        shell
            .handle_rpc(
                "settings.set",
                json!({ "patch": { "webPicturesShown": true, "language": "pl" } }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(updated.web_pictures_shown);
    assert!(settings_get(&mut shell).web_pictures_shown);

    // The desktop and browser shells persist the whole snapshot as JSON and restore it into a new
    // engine on the next start.
    let persisted = serde_json::to_string(&shell.settings_snapshot()).unwrap();
    assert!(persisted.contains("\"webPicturesShown\":true"));

    let mut reopened = make_shell();
    assert!(!settings_get(&mut reopened).web_pictures_shown);
    reopened
        .restore_settings_snapshot(serde_json::from_str(&persisted).unwrap())
        .unwrap();
    assert!(settings_get(&mut reopened).web_pictures_shown);

    // Turning it off again sticks as well.
    let off: AppSettingsSnapshot = serde_json::from_value(
        reopened
            .handle_rpc(
                "settings.set",
                json!({ "patch": { "webPicturesShown": false } }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!off.web_pictures_shown);
}
