//! Property tests for `brulion-app-sync` pure config, formatting, address, and parser helpers.

mod common;

use std::rc::Rc;
use std::sync::Arc;

use brulion_app_sync::{
    FsSecretStore, MemorySettingsStore, SecretStore, SettingsStore, SyncRuntime, WorkspaceGitHub,
    WorkspaceSync, dav_url_for, default_folder, is_loopback_url, nextcloud_remote,
    nextcloud_remote_folder, parse_syncthing_config, same_nextcloud_account,
};
use brulion_vault::MemFs;
use brulion_vault::fs::VaultFs;
use proptest::prelude::*;

use common::TestRuntime;

fn folder_segment() -> impl Strategy<Value = String> {
    "[A-Za-z0-9_ąćęłńóśźżĄĆĘŁŃÓŚŹŻ-]{1,12}"
}

fn folder_path() -> impl Strategy<Value = String> {
    prop::collection::vec(folder_segment(), 1..=3).prop_map(|parts| parts.join("/"))
}

fn host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,10}[a-z0-9]"
}

fn user_name() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,16}"
}

proptest! {
    #[test]
    fn default_folder_is_non_empty_and_idempotent(raw in ".*") {
        let once = default_folder(&raw);
        prop_assert!(!once.is_empty());
        prop_assert_eq!(default_folder(&once), once);
    }

    #[test]
    fn same_nextcloud_account_is_reflexive_symmetric_and_normalized(
        host in host_label(),
        tld in "[a-z]{2,4}",
        user in user_name(),
        slashes in 0usize..=3,
    ) {
        let url_a = format!("https://{host}.{tld}{}", "/".repeat(slashes));
        let url_b = format!("{}.{}", host.to_uppercase(), tld.to_uppercase());
        let padded_user = format!(" {user} ");
        prop_assert!(same_nextcloud_account(&url_a, &user, &url_a, &user));
        prop_assert!(same_nextcloud_account(&url_a, &user, &url_b, &padded_user));
        prop_assert_eq!(
            same_nextcloud_account(&url_a, &user, &url_b, &user),
            same_nextcloud_account(&url_b, &user, &url_a, &user),
        );
    }

    #[test]
    fn nextcloud_remote_round_trips_folder(
        host in host_label(),
        user in user_name(),
        folder in folder_path(),
    ) {
        let url = format!("https://{host}.example.pl");
        let remote = nextcloud_remote(&url, &user, &folder);
        prop_assert!(!remote.is_empty());
        let extracted = nextcloud_remote_folder(&url, &user, &remote);
        prop_assert_eq!(&extracted, &folder);
        let dav = dav_url_for(&url, &user, &extracted);
        prop_assert!(!dav.is_empty());
    }

    #[test]
    fn parse_syncthing_config_never_panics_on_arbitrary_bytes(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
        let _ = parse_syncthing_config(&bytes);
    }

    #[test]
    fn parse_syncthing_config_round_trips_valid_loopback(
        port in 1024u16..=65535u16,
        tls in any::<bool>(),
        key in "[A-Za-z0-9_-]{4,32}",
    ) {
        let xml = format!(
            "<configuration><gui enabled=\"true\" tls=\"{tls}\"><address>127.0.0.1:{port}</address><apikey>{key}</apikey></gui></configuration>"
        );
        let parsed = parse_syncthing_config(xml.as_bytes()).expect("valid loopback config");
        prop_assert_eq!(&parsed.api_key, &key);
        let scheme = if tls { "https" } else { "http" };
        let expected_url = format!("{scheme}://127.0.0.1:{port}");
        prop_assert_eq!(parsed.url.as_str(), expected_url.as_str());
        prop_assert!(is_loopback_url(&parsed.url));
    }

    #[test]
    fn sync_text_helpers_never_panic(
        code in "\\PC{0,32}",
        status in -10i32..=600i32,
        a in -5i32..=20i32,
        b in -5i32..=20i32,
        c in -5i32..=20i32,
        d in -5i32..=20i32,
    ) {
        let rt = TestRuntime::new();
        let sync = WorkspaceSync::new(Rc::clone(&rt) as Rc<dyn SyncRuntime>);
        let _ = sync.file_error_text(&code, status);
        let _ = sync.trigger_text(&code);
        let _ = sync.folder_counts_text(a, b, c, d);
        let _ = sync.file_moves_text(a, b);
    }

    #[test]
    fn github_pure_helpers_never_panic(
        address in "\\PC{0,80}",
        folder in "\\PC{0,40}",
        code in "\\PC{0,24}",
        message in "\\PC{0,40}",
        count in -5i32..=100i32,
    ) {
        let rt = TestRuntime::new();
        let fs = MemFs::new();
        let settings = Rc::new(MemorySettingsStore::new()) as Rc<dyn SettingsStore>;
        let secrets = Rc::new(FsSecretStore::new(Arc::new(fs.clone()) as Arc<dyn VaultFs>))
            as Rc<dyn SecretStore>;
        let gh = WorkspaceGitHub::new(
            Rc::clone(&rt) as Rc<dyn SyncRuntime>,
            settings,
            secrets,
            Arc::new(fs) as Arc<dyn VaultFs>,
        );
        gh.set_notebooks_root("/notebooks/GitHub");
        let parsed = gh.parse_address(&address);
        if parsed.valid {
            prop_assert!(!parsed.full_name.is_empty());
            prop_assert!(!parsed.host_name.is_empty());
        }
        let _ = gh.suggested_folder(&address, &folder);
        let _ = gh.error_text(&code, &message, 0, -1);
        let _ = gh.problem_text(&code);
        prop_assert!(!gh.default_commit_message(count).is_empty());
        prop_assert!(!gh.default_proposal_title(count).is_empty());
    }
}
