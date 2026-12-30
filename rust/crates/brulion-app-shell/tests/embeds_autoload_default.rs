//! Opt-in auto-load for embedded X posts and YouTube videos is off until the user turns it on
//! (docs/SYNTAX.md, docs/PRIVACY.md): a fresh profile and legacy persisted JSON missing the keys
//! must not contact `platform.twitter.com` or `youtube-nocookie.com`.

use std::sync::Arc;

use brulion_app_shell::{AppSettingsSnapshot, AppShell, ShellConfig};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::json;

fn make_shell() -> AppShell {
    let fs = Arc::new(MemFs::new());
    let dt = jiff::civil::date(2026, 12, 29).at(19, 30, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_798_572_600_000));
    AppShell::new(fs, clock, ShellConfig::default())
}

fn settings_get(shell: &mut AppShell) -> AppSettingsSnapshot {
    serde_json::from_value(shell.handle_rpc("settings.get", json!({})).unwrap()).unwrap()
}

#[test]
fn default_snapshot_keeps_embed_autoload_off() {
    let snap = AppSettingsSnapshot::default();
    assert!(!snap.auto_load_x_embeds);
    assert!(!snap.auto_load_youtube_embeds);
    assert!(!snap.auto_load_media_embeds);
    assert!(!snap.auto_load_social_embeds);
    assert!(!snap.auto_load_link_previews);
}

#[test]
fn fresh_shell_reports_embed_autoload_off() {
    let mut shell = make_shell();
    let snap = settings_get(&mut shell);
    assert!(!snap.auto_load_x_embeds);
    assert!(!snap.auto_load_youtube_embeds);
    assert!(!snap.auto_load_media_embeds);
    assert!(!snap.auto_load_social_embeds);
    assert!(!snap.auto_load_link_previews);
    let raw = shell.handle_rpc("settings.get", json!({})).unwrap();
    assert_eq!(raw["autoLoadXEmbeds"], json!(false));
    assert_eq!(raw["autoLoadYouTubeEmbeds"], json!(false));
    assert_eq!(raw["autoLoadMediaEmbeds"], json!(false));
    assert_eq!(raw["autoLoadSocialEmbeds"], json!(false));
    assert_eq!(raw["autoLoadLinkPreviews"], json!(false));
}

#[test]
fn persisted_snapshot_without_embed_autoload_fields_defaults_off() {
    let mut raw = serde_json::to_value(AppSettingsSnapshot::default()).unwrap();
    let obj = raw.as_object_mut().unwrap();
    obj.remove("autoLoadXEmbeds");
    obj.remove("autoLoadYouTubeEmbeds");
    obj.remove("autoLoadMediaEmbeds");
    obj.remove("autoLoadSocialEmbeds");
    obj.remove("autoLoadLinkPreviews");
    let restored: AppSettingsSnapshot = serde_json::from_value(raw).unwrap();
    assert!(!restored.auto_load_x_embeds);
    assert!(!restored.auto_load_youtube_embeds);
    assert!(!restored.auto_load_media_embeds);
    assert!(!restored.auto_load_social_embeds);
    assert!(!restored.auto_load_link_previews);
}

#[test]
fn embed_autoload_round_trips_persist_and_clear() {
    let mut shell = make_shell();
    let updated: AppSettingsSnapshot = serde_json::from_value(
        shell
            .handle_rpc(
                "settings.set",
                json!({
                    "patch": {
                        "autoLoadXEmbeds": true,
                        "autoLoadYouTubeEmbeds": true,
                        "autoLoadMediaEmbeds": true,
                        "autoLoadSocialEmbeds": true,
                        "autoLoadLinkPreviews": true
                    }
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(updated.auto_load_x_embeds);
    assert!(updated.auto_load_youtube_embeds);
    assert!(updated.auto_load_media_embeds);
    assert!(updated.auto_load_social_embeds);
    assert!(updated.auto_load_link_previews);

    let persisted = serde_json::to_string(&shell.settings_snapshot()).unwrap();
    assert!(persisted.contains("\"autoLoadXEmbeds\":true"));
    assert!(persisted.contains("\"autoLoadYouTubeEmbeds\":true"));
    assert!(persisted.contains("\"autoLoadMediaEmbeds\":true"));
    assert!(persisted.contains("\"autoLoadSocialEmbeds\":true"));
    assert!(persisted.contains("\"autoLoadLinkPreviews\":true"));

    let mut reopened = make_shell();
    assert!(!settings_get(&mut reopened).auto_load_x_embeds);
    assert!(!settings_get(&mut reopened).auto_load_youtube_embeds);
    assert!(!settings_get(&mut reopened).auto_load_media_embeds);
    assert!(!settings_get(&mut reopened).auto_load_social_embeds);
    assert!(!settings_get(&mut reopened).auto_load_link_previews);
    reopened
        .restore_settings_snapshot(serde_json::from_str(&persisted).unwrap())
        .unwrap();
    let restored = settings_get(&mut reopened);
    assert!(restored.auto_load_x_embeds);
    assert!(restored.auto_load_youtube_embeds);
    assert!(restored.auto_load_media_embeds);
    assert!(restored.auto_load_social_embeds);
    assert!(restored.auto_load_link_previews);

    // Turning each off independently clears only that key.
    let without_x: AppSettingsSnapshot = serde_json::from_value(
        reopened
            .handle_rpc(
                "settings.set",
                json!({ "patch": { "autoLoadXEmbeds": false } }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!without_x.auto_load_x_embeds);
    assert!(without_x.auto_load_youtube_embeds);
    assert!(without_x.auto_load_media_embeds);
    assert!(without_x.auto_load_social_embeds);
    assert!(without_x.auto_load_link_previews);

    let without_yt: AppSettingsSnapshot = serde_json::from_value(
        reopened
            .handle_rpc(
                "settings.set",
                json!({ "patch": { "autoLoadYouTubeEmbeds": false } }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!without_yt.auto_load_x_embeds);
    assert!(!without_yt.auto_load_youtube_embeds);
    assert!(without_yt.auto_load_media_embeds);
    assert!(without_yt.auto_load_social_embeds);
    assert!(without_yt.auto_load_link_previews);

    let only_social_and_links: AppSettingsSnapshot = serde_json::from_value(
        reopened
            .handle_rpc(
                "settings.set",
                json!({ "patch": { "autoLoadMediaEmbeds": false } }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!only_social_and_links.auto_load_x_embeds);
    assert!(!only_social_and_links.auto_load_youtube_embeds);
    assert!(!only_social_and_links.auto_load_media_embeds);
    assert!(only_social_and_links.auto_load_social_embeds);
    assert!(only_social_and_links.auto_load_link_previews);

    let only_links: AppSettingsSnapshot = serde_json::from_value(
        reopened
            .handle_rpc(
                "settings.set",
                json!({ "patch": { "autoLoadSocialEmbeds": false } }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!only_links.auto_load_x_embeds);
    assert!(!only_links.auto_load_youtube_embeds);
    assert!(!only_links.auto_load_media_embeds);
    assert!(!only_links.auto_load_social_embeds);
    assert!(only_links.auto_load_link_previews);

    let all_off: AppSettingsSnapshot = serde_json::from_value(
        reopened
            .handle_rpc(
                "settings.set",
                json!({ "patch": { "autoLoadLinkPreviews": false } }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(!all_off.auto_load_x_embeds);
    assert!(!all_off.auto_load_youtube_embeds);
    assert!(!all_off.auto_load_media_embeds);
    assert!(!all_off.auto_load_social_embeds);
    assert!(!all_off.auto_load_link_previews);
}

#[test]
fn link_preview_guard_helpers_reflect_setting_and_mdenc_lock_state() {
    let mut shell = make_shell();
    assert!(!shell.auto_load_link_previews());
    assert!(!shell.is_encrypted_note_locked("notes/Public.md"));
    assert!(shell.is_encrypted_note_locked("notes/Secret.mdenc"));

    shell
        .handle_rpc(
            "settings.set",
            json!({ "patch": { "autoLoadLinkPreviews": true } }),
        )
        .unwrap();
    assert!(shell.auto_load_link_previews());
}
