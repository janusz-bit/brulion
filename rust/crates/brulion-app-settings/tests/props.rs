//! Property-based tests (`proptest`) for `brulion-app-settings`.

use std::collections::HashSet;

use brulion_app_settings::{
    AppLockController, AppSettings, MAX_RECENT_VAULTS, MemoryLockHost, clean_interface_scale,
    demo_vault_files, display_path, is_under, nextcloud_remote, nextcloud_remote_folder,
    stepped_interface_scale,
};
use jiff::civil::{Date, DateTime, Time};
use proptest::prelude::*;

proptest! {
    #[test]
    fn font_scale_is_always_clamped(raw in -1000.0f64..1000.0f64) {
        let mut s = AppSettings::in_memory();
        s.set_font_scale(raw);
        let got = s.font_scale();
        prop_assert!((0.85..=1.4).contains(&got), "got {got} for {raw}");
    }

    #[test]
    fn interface_scale_is_zero_or_in_range_and_idempotent(raw in -10.0f64..20.0f64) {
        let clean = clean_interface_scale(raw);
        prop_assert!(clean == 0.0 || (0.8..=2.0).contains(&clean), "clean={clean}");
        prop_assert!((clean_interface_scale(clean) - clean).abs() < 1e-12);
    }

    #[test]
    fn stepped_interface_scale_stays_in_bounds(
        current in 0.5f64..2.5f64,
        steps in -20i32..20i32,
    ) {
        let next = stepped_interface_scale(current, steps);
        prop_assert!((0.8..=2.0).contains(&next), "next={next}");
    }

    #[test]
    fn editor_width_is_zero_or_clamped(raw in -5000i32..10000i32) {
        let mut s = AppSettings::in_memory();
        s.set_editor_width(raw);
        let got = s.editor_width();
        prop_assert!(got == 0 || (480..=1600).contains(&got), "got {got} for {raw}");
    }

    #[test]
    fn custom_accent_is_empty_or_lowercase_hex(raw in "\\PC{0,32}") {
        let mut s = AppSettings::in_memory();
        s.set_custom_accent(&raw);
        let got = s.custom_accent();
        if !got.is_empty() {
            prop_assert_eq!(got.len(), 7);
            prop_assert!(got.starts_with('#'));
            prop_assert!(got[1..].bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        }
    }

    #[test]
    fn clean_font_family_is_idempotent_and_safe(raw in "\\PC{0,200}") {
        let clean = AppSettings::clean_font_family(&raw);
        prop_assert_eq!(AppSettings::clean_font_family(&clean), clean.clone());
        prop_assert!(clean.encode_utf16().count() <= 128);
        let has_forbidden = clean
            .chars()
            .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}');
        prop_assert!(!has_forbidden);
    }

    #[test]
    fn bottom_nav_tabs_always_five_unique_valid_views(
        views in prop::collection::vec("[a-zA-Ząćęłńóśźż]{0,12}", 0..10),
    ) {
        let mut s = AppSettings::in_memory();
        s.set_bottom_nav_tabs(&views);
        let got = s.bottom_nav_tabs();
        prop_assert_eq!(got.len(), 5);
        let unique: HashSet<&String> = got.iter().collect();
        prop_assert_eq!(unique.len(), 5);
        let allowed = AppSettings::bottom_nav_views();
        for v in &got {
            prop_assert!(allowed.contains(v), "unexpected view {v}");
            prop_assert_ne!(v, "code");
            prop_assert_ne!(v, "menu");
            prop_assert_ne!(v, "capture");
        }
    }

    #[test]
    fn sidebar_sections_always_permutation_of_three(
        ids in prop::collection::vec("[a-zA-Ząćęłńóśźż]{0,12}", 0..8),
    ) {
        let mut s = AppSettings::in_memory();
        s.set_sidebar_sections(&ids);
        let mut got = s.sidebar_sections();
        prop_assert_eq!(got.len(), 3);
        got.sort();
        prop_assert_eq!(got, vec!["favorites", "pages", "recent"]);
    }

    #[test]
    fn recent_vaults_capped_and_deduplicated(
        names in prop::collection::vec("[a-z0-9ąćęłńóśźż _-]{1,12}", 1..25),
    ) {
        let mut s = AppSettings::in_memory();
        for name in &names {
            s.add_recent_vault(&format!("/vaults/{name}"), None);
        }
        let list = s.recent_vaults();
        prop_assert!(list.len() <= MAX_RECENT_VAULTS);
        let unique: HashSet<&str> = list.iter().map(|e| e.path.as_str()).collect();
        prop_assert_eq!(unique.len(), list.len());
    }

    #[test]
    fn is_under_never_matches_root_and_display_path_handles_unicode(
        path in "\\PC{0,64}",
        home in "[a-zA-Z0-9ąćęłńóśźż_-]{1,12}",
    ) {
        prop_assert!(!is_under(&path, &["/".to_owned()]));
        let abs_home = format!("/home/{home}");
        prop_assert_eq!(display_path(&abs_home, &abs_home), "~");
        let _ = display_path(&path, &abs_home);
    }

    #[test]
    fn nextcloud_remote_round_trips_safe_folder_names(
        seg1 in "[a-zA-Z0-9ąćęłńóśźżĄĆĘŁŃÓŚŹŻ ]{1,12}",
        seg2 in "[a-zA-Z0-9ąćęłńóśźżĄĆĘŁŃÓŚŹŻ ]{1,12}",
    ) {
        let folder = format!("{}/{}", seg1.trim(), seg2.trim());
        prop_assume!(!seg1.trim().is_empty() && !seg2.trim().is_empty());
        let url = "https://chmura.example.pl";
        let user = "Łucja";
        let remote = nextcloud_remote(url, user, &folder);
        prop_assert!(!remote.is_empty());
        let back = nextcloud_remote_folder(url, user, &remote);
        prop_assert_eq!(back, folder);
    }

    #[test]
    fn demo_vault_files_have_no_unfilled_placeholders_for_any_date(
        year in 1970i16..=2100i16,
        month in 1i8..=12i8,
        day in 1i8..=28i8,
        lang in prop::sample::select(vec!["en", "pl", "de", "fr", ""]),
    ) {
        let now = DateTime::from_parts(
            Date::new(year, month, day).unwrap(),
            Time::constant(10, 0, 0, 0),
        );
        let files = demo_vault_files(now, lang);
        prop_assert_eq!(files.len(), 15);
        for f in &files {
            prop_assert!(f.content.ends_with('\n'));
            let has_today = f.content.contains("{today}");
            let has_in2 = f.content.contains("{in2}");
            let has_docs = f.content.contains("{docs}");
            prop_assert!(!has_today);
            prop_assert!(!has_in2);
            prop_assert!(!has_docs);
        }
    }

    #[test]
    fn applock_timeouts_clamp_and_pin_validity_matches_spec(
        bg in -1000i32..5000i32,
        idle in -1000i32..5000i32,
        pin in "[0-9a-z]{0,20}",
    ) {
        let mut settings = AppSettings::in_memory();
        let mut host = MemoryLockHost::new();
        let mut lock = AppLockController::new();
        lock.init(&settings, &mut host);
        lock.set_background_minutes(&mut settings, &mut host, bg);
        lock.set_idle_minutes(&mut settings, &mut host, idle);
        prop_assert!((0..=24 * 60).contains(&lock.background_minutes(&settings, &host)));
        prop_assert!((0..=24 * 60).contains(&lock.idle_minutes(&settings)));
        let expected_valid = (4..=16).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit());
        prop_assert_eq!(AppLockController::valid_pin(&pin), expected_valid);
    }
}
