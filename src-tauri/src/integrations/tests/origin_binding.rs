//! Tests ensuring stored integration secrets stay bound to their original host kind and origin.

use std::cell::RefCell;
use std::rc::Rc;

use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::Callback;

use crate::paths::{
    GitHostKind, PersistedCalDavAccount, PersistedCalDavConfig, PersistedGitHubConfig,
    PersistedSyncthingConfig,
};
use crate::sync::SyncEventLoop;

use super::super::commands::{
    resolve_caldav_test_config, resolve_github_test_config, resolve_syncthing_status_config,
};
use super::super::config::{merge_caldav_config, merge_github_config, merge_syncthing_config};
use super::super::dto::{
    SaveCalDavAccountArgs, SaveCalDavConfigArgs, SaveGitHubConfigArgs, SaveSyncthingConfigArgs,
};
use super::super::syncthing::{SyncthingFileCounts, query_syncthing_status_with_transport};

#[test]
fn github_merge_and_test_bind_token_to_host_kind_and_origin() {
    struct GitOriginCase {
        kind: GitHostKind,
        stored_url: &'static str,
        same_urls: &'static [&'static str],
        diff_urls: &'static [&'static str],
        other_kind: GitHostKind,
    }

    let cases = [
        GitOriginCase {
            kind: GitHostKind::Github,
            stored_url: "",
            same_urls: &[
                "",
                "https://api.github.com",
                "https://API.GitHub.com:443/",
                "https://api.github.com/v3",
            ],
            diff_urls: &[
                "http://api.github.com",
                "https://api.github.com:8443",
                "https://api.github.com.żółć.pl",
                "https://zly.example",
                "https://github.com",
                "nie adres",
                "not-a-url",
                "https://",
                "file:///etc/passwd",
                "ftp://api.github.com",
                "javascript:alert(1)",
            ],
            other_kind: GitHostKind::Gitlab,
        },
        GitOriginCase {
            kind: GitHostKind::Gitlab,
            stored_url: "",
            same_urls: &["", "https://gitlab.com", "https://GitLab.com:443/api/v4/"],
            diff_urls: &[
                "https://api.github.com",
                "http://gitlab.com",
                "https://gitlab.com:8443/api/v4",
                "https://gitlab.com.żółć.pl/api/v4",
                "https://git.inny.example/api/v4",
                "nie adres",
                "https://",
                "file:///etc/passwd",
                "ftp://gitlab.com",
            ],
            other_kind: GitHostKind::Forgejo,
        },
        GitOriginCase {
            kind: GitHostKind::Forgejo,
            stored_url: "https://forge.łąka.example/api/v1",
            same_urls: &[
                "https://forge.łąka.example",
                "https://FORGE.łąka.example:443/api/v1/",
                "https://forge.łąka.example/inne/ścieżki",
            ],
            diff_urls: &[
                "",
                "https://codeberg.org",
                "https://api.github.com",
                "http://forge.łąka.example/api/v1",
                "https://forge.łąka.example:8443/api/v1",
                "https://forge.łąka.example.żółć.pl/api/v1",
                "nie adres",
                "https://",
                "file:///etc/passwd",
                "ftp://forge.łąka.example",
            ],
            other_kind: GitHostKind::Gitlab,
        },
        GitOriginCase {
            kind: GitHostKind::Forgejo,
            stored_url: "",
            same_urls: &[
                "",
                "https://codeberg.org",
                "https://Codeberg.org:443/api/v1/",
            ],
            diff_urls: &[
                "https://api.github.com",
                "http://codeberg.org",
                "https://codeberg.org:8443",
                "https://zly.example",
                "nie adres",
                "file:///etc/passwd",
            ],
            other_kind: GitHostKind::Github,
        },
    ];

    for GitOriginCase {
        kind,
        stored_url,
        same_urls,
        diff_urls,
        other_kind,
    } in cases
    {
        let existing = PersistedGitHubConfig {
            host_kind: kind,
            api_base_url: stored_url.to_owned(),
            owner: "jan".to_owned(),
            repo: "notatki".to_owned(),
            branch: "main".to_owned(),
            subdir: "vault".to_owned(),
            token: "tajny-token-żółć".to_owned(),
            ..PersistedGitHubConfig::default()
        };

        // Unrelated edits with the same (host_kind, origin) keep the stored token.
        for &same in same_urls {
            for input_tok in [None, Some("   ".to_owned())] {
                let args = SaveGitHubConfigArgs {
                    host_kind: kind,
                    api_base_url: same.to_owned(),
                    owner: "łukasz".to_owned(),
                    repo: "zażółć".to_owned(),
                    branch: "gęśla".to_owned(),
                    subdir: "jaźń".to_owned(),
                    token: input_tok,
                    clear_token: false,
                    auto_pull_on_open: true,
                    commit_author_name: "Łukasz Żółć".to_owned(),
                    commit_author_email: "lukasz@example.org".to_owned(),
                };
                let merged = merge_github_config(&existing, args.clone());
                assert_eq!(
                    merged.token, "tajny-token-żółć",
                    "merge should keep token for {kind:?} {stored_url:?} -> {same:?}"
                );
                let tested = resolve_github_test_config(&existing, Some(args));
                assert_eq!(
                    tested.token, "tajny-token-żółć",
                    "test should keep token for {kind:?} {stored_url:?} -> {same:?}"
                );
            }
        }

        // Changing origin, scheme, port, or passing malformed/non-http(s) URLs drops token.
        for &diff in diff_urls {
            for input_tok in [None, Some("   ".to_owned())] {
                let args = SaveGitHubConfigArgs {
                    host_kind: kind,
                    api_base_url: diff.to_owned(),
                    owner: "jan".to_owned(),
                    repo: "notatki".to_owned(),
                    branch: "main".to_owned(),
                    token: input_tok,
                    ..SaveGitHubConfigArgs::default()
                };
                let merged = merge_github_config(&existing, args.clone());
                assert_eq!(
                    merged.token, "",
                    "merge must drop token for {kind:?} {stored_url:?} -> {diff:?}"
                );
                let tested = resolve_github_test_config(&existing, Some(args));
                assert_eq!(
                    tested.token, "",
                    "test must omit token for {kind:?} {stored_url:?} -> {diff:?}"
                );
            }
        }

        // Changing host_kind drops the token even when api_base_url stays identical.
        let kind_switch = SaveGitHubConfigArgs {
            host_kind: other_kind,
            api_base_url: stored_url.to_owned(),
            owner: "jan".to_owned(),
            repo: "notatki".to_owned(),
            branch: "main".to_owned(),
            token: None,
            ..SaveGitHubConfigArgs::default()
        };
        assert_eq!(
            merge_github_config(&existing, kind_switch.clone()).token,
            "",
            "merge must drop token on host_kind change {kind:?} -> {other_kind:?}"
        );
        assert_eq!(
            resolve_github_test_config(&existing, Some(kind_switch)).token,
            "",
            "test must omit token on host_kind change {kind:?} -> {other_kind:?}"
        );

        // Explicit new token works on new origin/host_kind; clear_token always clears.
        let replaced = SaveGitHubConfigArgs {
            host_kind: other_kind,
            api_base_url: "https://nowy.żółć.example".to_owned(),
            owner: "jan".to_owned(),
            repo: "notatki".to_owned(),
            token: Some("  nowy-token-ąę  ".to_owned()),
            clear_token: false,
            ..SaveGitHubConfigArgs::default()
        };
        assert_eq!(
            merge_github_config(&existing, replaced.clone()).token,
            "nowy-token-ąę"
        );
        assert_eq!(
            resolve_github_test_config(&existing, Some(replaced)).token,
            "nowy-token-ąę"
        );

        let cleared = SaveGitHubConfigArgs {
            host_kind: kind,
            api_base_url: stored_url.to_owned(),
            token: Some("ignored".to_owned()),
            clear_token: true,
            ..SaveGitHubConfigArgs::default()
        };
        assert_eq!(merge_github_config(&existing, cleared.clone()).token, "");
        assert_eq!(
            resolve_github_test_config(&existing, Some(cleared)).token,
            ""
        );
    }

    // Malformed or non-http(s) stored URLs must never preserve/send a stored token either.
    for bad in [
        "nie adres",
        "https://",
        "file:///etc/passwd",
        "ftp://git.example.org",
    ] {
        let malformed = PersistedGitHubConfig {
            host_kind: GitHostKind::Gitlab,
            api_base_url: bad.to_owned(),
            token: "stary-wyciek".to_owned(),
            ..PersistedGitHubConfig::default()
        };
        let same_bad_args = SaveGitHubConfigArgs {
            host_kind: GitHostKind::Gitlab,
            api_base_url: bad.to_owned(),
            token: None,
            ..SaveGitHubConfigArgs::default()
        };
        assert_eq!(
            merge_github_config(&malformed, same_bad_args.clone()).token,
            "",
            "malformed existing URL {bad:?} must not preserve stored token on merge"
        );
        assert_eq!(
            resolve_github_test_config(&malformed, Some(same_bad_args)).token,
            "",
            "malformed existing URL {bad:?} must not send stored token on draft test"
        );
        assert_eq!(
            resolve_github_test_config(&malformed, None).token,
            "",
            "malformed existing URL {bad:?} must not send stored token on saved test"
        );
    }
}

#[test]
fn caldav_merge_and_test_bind_primary_password_to_origin() {
    let existing = PersistedCalDavConfig {
        enabled: true,
        server_url: "https://cal.example.org/dav/".to_owned(),
        username: "żaneta".to_owned(),
        password: "hasło-główne-żółć".to_owned(),
        email_addresses: vec!["zaneta@example.org".to_owned()],
        calendar_url: "https://cal.example.org/dav/kalendarz/".to_owned(),
        task_list_url: "https://cal.example.org/dav/zadania/".to_owned(),
        sync_tasks_bidirectional: false,
        alarms_enabled: true,
        ..PersistedCalDavConfig::default()
    };

    // Same origin (different case, default port, path) and unrelated edits keep password.
    for same in [
        "https://cal.example.org/dav/",
        "https://CAL.example.org:443/inna-ścieżka/",
        "https://cal.example.org",
    ] {
        for input_pwd in [None, Some(String::new())] {
            let args = SaveCalDavConfigArgs {
                enabled: false,
                server_url: same.to_owned(),
                username: "łukasz".to_owned(),
                password: input_pwd,
                clear_password: false,
                email_addresses: Some(vec!["łukasz@example.org".to_owned()]),
                calendar_url: "https://cal.example.org/dav/nowy/".to_owned(),
                task_list_url: "https://cal.example.org/dav/nowe-zadania/".to_owned(),
                sync_tasks_bidirectional: true,
                alarms_enabled: Some(false),
                ..SaveCalDavConfigArgs::default()
            };
            assert_eq!(
                merge_caldav_config(&existing, args.clone()).password,
                "hasło-główne-żółć",
                "merge should keep password for same origin {same:?}"
            );
            assert_eq!(
                resolve_caldav_test_config(&existing, Some(args)).password,
                "hasło-główne-żółć",
                "test should keep password for same origin {same:?}"
            );
        }
    }
    assert_eq!(
        resolve_caldav_test_config(&existing, None).password,
        "hasło-główne-żółć"
    );

    // Changed origin, scheme, port, empty, or malformed/non-http(s) URL drops password.
    for bad_or_moved in [
        "http://cal.example.org/dav/",
        "https://cal.example.org:8443/dav/",
        "https://cal.example.org.żółć.pl/dav/",
        "https://zly.example/dav/",
        "nie adres",
        "not-a-url",
        "https://",
        "file:///etc/passwd",
        "ftp://cal.example.org/dav/",
        "javascript:alert(1)",
        "",
    ] {
        for input_pwd in [None, Some(String::new())] {
            let args = SaveCalDavConfigArgs {
                enabled: true,
                server_url: bad_or_moved.to_owned(),
                username: "żaneta".to_owned(),
                password: input_pwd,
                calendar_url: if bad_or_moved.is_empty() {
                    String::new()
                } else {
                    // Even when calendar_url still points at the old origin, a changed or
                    // malformed server_url must NOT fall back and reuse the stored password.
                    "https://cal.example.org/dav/kalendarz/".to_owned()
                },
                ..SaveCalDavConfigArgs::default()
            };
            assert_eq!(
                merge_caldav_config(&existing, args.clone()).password,
                "",
                "merge must drop primary password for {bad_or_moved:?}"
            );
            assert_eq!(
                resolve_caldav_test_config(&existing, Some(args)).password,
                "",
                "test must omit primary password for {bad_or_moved:?}"
            );
        }
    }

    // Explicit replacement password works on a new origin; clear_password always clears.
    let replaced = SaveCalDavConfigArgs {
        enabled: true,
        server_url: "https://nowy.łąka.example/dav/".to_owned(),
        username: "żaneta".to_owned(),
        password: Some("nowe hasło ąę".to_owned()),
        clear_password: false,
        ..SaveCalDavConfigArgs::default()
    };
    assert_eq!(
        merge_caldav_config(&existing, replaced.clone()).password,
        "nowe hasło ąę"
    );
    assert_eq!(
        resolve_caldav_test_config(&existing, Some(replaced)).password,
        "nowe hasło ąę"
    );
    let cleared = SaveCalDavConfigArgs {
        enabled: true,
        server_url: existing.server_url.clone(),
        password: Some("ignored".to_owned()),
        clear_password: true,
        ..SaveCalDavConfigArgs::default()
    };
    assert_eq!(merge_caldav_config(&existing, cleared.clone()).password, "");
    assert_eq!(
        resolve_caldav_test_config(&existing, Some(cleared)).password,
        ""
    );

    // Fallback origin from calendar_url / task_list_url when server_url is blank.
    let cal_only = PersistedCalDavConfig {
        enabled: true,
        server_url: String::new(),
        calendar_url: "https://kal.example.org/dav/żółć/".to_owned(),
        task_list_url: String::new(),
        password: "hasło-kal".to_owned(),
        ..PersistedCalDavConfig::default()
    };
    assert_eq!(
        merge_caldav_config(
            &cal_only,
            SaveCalDavConfigArgs {
                enabled: true,
                server_url: String::new(),
                calendar_url: "https://KAL.example.org:443/dav/inne/".to_owned(),
                password: None,
                ..SaveCalDavConfigArgs::default()
            },
        )
        .password,
        "hasło-kal"
    );
    assert_eq!(
        resolve_caldav_test_config(
            &cal_only,
            Some(SaveCalDavConfigArgs {
                enabled: true,
                server_url: "https://kal.example.org".to_owned(),
                password: None,
                ..SaveCalDavConfigArgs::default()
            }),
        )
        .password,
        "hasło-kal"
    );
    assert_eq!(
        merge_caldav_config(
            &cal_only,
            SaveCalDavConfigArgs {
                enabled: true,
                server_url: String::new(),
                calendar_url: "https://zly.example/dav/żółć/".to_owned(),
                password: None,
                ..SaveCalDavConfigArgs::default()
            },
        )
        .password,
        ""
    );

    let task_only = PersistedCalDavConfig {
        enabled: true,
        server_url: String::new(),
        calendar_url: String::new(),
        task_list_url: "https://zadania.example.org/lists/1/".to_owned(),
        password: "hasło-zadania".to_owned(),
        ..PersistedCalDavConfig::default()
    };
    assert_eq!(
        merge_caldav_config(
            &task_only,
            SaveCalDavConfigArgs {
                enabled: true,
                server_url: String::new(),
                calendar_url: String::new(),
                task_list_url: "https://ZADANIA.example.org:443/lists/2/".to_owned(),
                password: None,
                ..SaveCalDavConfigArgs::default()
            },
        )
        .password,
        "hasło-zadania"
    );
    assert_eq!(
        merge_caldav_config(
            &task_only,
            SaveCalDavConfigArgs {
                enabled: true,
                server_url: String::new(),
                calendar_url: String::new(),
                task_list_url: "http://zadania.example.org/lists/1/".to_owned(),
                password: None,
                ..SaveCalDavConfigArgs::default()
            },
        )
        .password,
        ""
    );

    // Malformed stored primary URL never preserves or sends its password.
    let malformed = PersistedCalDavConfig {
        enabled: true,
        server_url: "file:///etc/passwd".to_owned(),
        password: "stary-wyciek".to_owned(),
        ..PersistedCalDavConfig::default()
    };
    assert_eq!(
        merge_caldav_config(
            &malformed,
            SaveCalDavConfigArgs {
                enabled: true,
                server_url: "file:///etc/passwd".to_owned(),
                password: None,
                ..SaveCalDavConfigArgs::default()
            },
        )
        .password,
        ""
    );
    assert_eq!(resolve_caldav_test_config(&malformed, None).password, "");
}

#[test]
fn caldav_merge_and_test_bind_extra_account_passwords_to_origin() {
    let existing = PersistedCalDavConfig {
        enabled: true,
        server_url: "https://dom.example.org/dav/".to_owned(),
        username: "jan@dom.example.org".to_owned(),
        password: "hasło-główne".to_owned(),
        extra_accounts: vec![
            PersistedCalDavAccount {
                id: "praca-łódź".to_owned(),
                label: "Kalendarz żółć — ąćęłńóśźż".to_owned(),
                enabled: true,
                server_url: "https://praca.example.org/dav/".to_owned(),
                username: "jan@praca.example.org".to_owned(),
                password: "hasło-praca-żółć".to_owned(),
                email_addresses: vec!["jan@praca.example.org".to_owned()],
                calendar_url: "https://praca.example.org/dav/cal/".to_owned(),
                calendar_name: "Kalendarz żółć".to_owned(),
                task_list_url: String::new(),
                sync_tasks_bidirectional: false,
                alarms_enabled: true,
            },
            PersistedCalDavAccount {
                id: "zadania-gdańsk".to_owned(),
                label: "Zadania — Gdańsk".to_owned(),
                enabled: true,
                server_url: String::new(),
                username: "jan@zadania.example.org".to_owned(),
                password: "hasło-zadania-ąę".to_owned(),
                email_addresses: Vec::new(),
                calendar_url: String::new(),
                calendar_name: String::new(),
                task_list_url: "https://tasks.example.org/dav/zadania/".to_owned(),
                sync_tasks_bidirectional: true,
                alarms_enabled: false,
            },
        ],
        ..PersistedCalDavConfig::default()
    };

    // Same origin with changed metadata/paths preserves each extra account's password.
    let same_extra = SaveCalDavAccountArgs {
        id: " praca-łódź ".to_owned(),
        label: "Kalendarz żółć — ąćęłńóśźż (edytowany)".to_owned(),
        enabled: false,
        server_url: "https://PRACA.example.org:443/nowa-ścieżka/".to_owned(),
        username: "nowy@praca.example.org".to_owned(),
        password: None,
        clear_password: false,
        email_addresses: vec!["nowy@praca.example.org".to_owned()],
        calendar_url: "https://praca.example.org/dav/inny/".to_owned(),
        calendar_name: "Święta ąćęłńóśźż".to_owned(),
        task_list_url: String::new(),
        sync_tasks_bidirectional: true,
        alarms_enabled: false,
    };
    let same_fallback = SaveCalDavAccountArgs {
        id: "zadania-gdańsk".to_owned(),
        label: "Zadania żółć — Gdańsk".to_owned(),
        enabled: true,
        server_url: String::new(),
        username: "jan@zadania.example.org".to_owned(),
        password: Some(String::new()),
        clear_password: false,
        email_addresses: Vec::new(),
        calendar_url: String::new(),
        calendar_name: String::new(),
        task_list_url: "https://TASKS.example.org:443/dav/inne/".to_owned(),
        sync_tasks_bidirectional: true,
        alarms_enabled: true,
    };
    let merged = merge_caldav_config(
        &existing,
        SaveCalDavConfigArgs {
            enabled: true,
            server_url: existing.server_url.clone(),
            extra_accounts: Some(vec![same_extra, same_fallback]),
            ..SaveCalDavConfigArgs::default()
        },
    );
    assert_eq!(merged.extra_accounts.len(), 2);
    assert_eq!(merged.extra_accounts[0].password, "hasło-praca-żółć");
    assert_eq!(merged.extra_accounts[1].password, "hasło-zadania-ąę");

    // Extra-account connection test preserves password only for its own origin.
    assert_eq!(
        resolve_caldav_test_config(
            &existing,
            Some(SaveCalDavConfigArgs {
                enabled: true,
                server_url: "https://PRACA.example.org:443/dav/".to_owned(),
                username: "jan@praca.example.org".to_owned(),
                password: None,
                account_id: Some("praca-łódź".to_owned()),
                ..SaveCalDavConfigArgs::default()
            }),
        )
        .password,
        "hasło-praca-żółć"
    );
    assert_eq!(
        resolve_caldav_test_config(
            &existing,
            Some(SaveCalDavConfigArgs {
                enabled: true,
                server_url: "https://tasks.example.org".to_owned(),
                username: "jan@zadania.example.org".to_owned(),
                password: None,
                account_id: Some("zadania-gdańsk".to_owned()),
                ..SaveCalDavConfigArgs::default()
            }),
        )
        .password,
        "hasło-zadania-ąę"
    );

    // Changed origin, scheme, port, or malformed URL drops password on save AND test.
    for bad_or_moved in [
        "http://praca.example.org/dav/",
        "https://praca.example.org:8443/dav/",
        "https://praca.example.org.żółć.pl/dav/",
        "https://dom.example.org/dav/",
        "https://zly.example/dav/",
        "nie adres",
        "https://",
        "file:///etc/passwd",
        "ftp://praca.example.org/dav/",
        "javascript:alert(1)",
    ] {
        let moved_merge = merge_caldav_config(
            &existing,
            SaveCalDavConfigArgs {
                enabled: true,
                server_url: existing.server_url.clone(),
                extra_accounts: Some(vec![SaveCalDavAccountArgs {
                    id: "praca-łódź".to_owned(),
                    label: "Kalendarz żółć — ąćęłńóśźż".to_owned(),
                    server_url: bad_or_moved.to_owned(),
                    calendar_url: "https://praca.example.org/dav/cal/".to_owned(),
                    password: None,
                    ..SaveCalDavAccountArgs::default()
                }]),
                ..SaveCalDavConfigArgs::default()
            },
        );
        assert_eq!(
            moved_merge.extra_accounts[0].password, "",
            "merge must drop extra account password for {bad_or_moved:?}"
        );

        let moved_test = resolve_caldav_test_config(
            &existing,
            Some(SaveCalDavConfigArgs {
                enabled: true,
                server_url: bad_or_moved.to_owned(),
                calendar_url: "https://praca.example.org/dav/cal/".to_owned(),
                password: None,
                account_id: Some("praca-łódź".to_owned()),
                ..SaveCalDavConfigArgs::default()
            }),
        );
        assert_eq!(
            moved_test.password, "",
            "test must omit extra account password for {bad_or_moved:?}"
        );
    }

    // Unknown account_id must never receive the primary account's password even on primary URL.
    assert_eq!(
        resolve_caldav_test_config(
            &existing,
            Some(SaveCalDavConfigArgs {
                enabled: true,
                server_url: existing.server_url.clone(),
                username: existing.username.clone(),
                password: None,
                account_id: Some("nieznane-konto".to_owned()),
                ..SaveCalDavConfigArgs::default()
            }),
        )
        .password,
        ""
    );

    // Explicit new password works for extra account test & save; clear_password clears it.
    let new_pwd_test = resolve_caldav_test_config(
        &existing,
        Some(SaveCalDavConfigArgs {
            enabled: true,
            server_url: "https://nowa-praca.example.org/dav/".to_owned(),
            username: "jan@praca.example.org".to_owned(),
            password: Some("nowe-hasło-praca".to_owned()),
            account_id: Some("praca-łódź".to_owned()),
            ..SaveCalDavConfigArgs::default()
        }),
    );
    assert_eq!(new_pwd_test.password, "nowe-hasło-praca");

    let cleared_test = resolve_caldav_test_config(
        &existing,
        Some(SaveCalDavConfigArgs {
            enabled: true,
            server_url: "https://praca.example.org/dav/".to_owned(),
            password: Some("ignored".to_owned()),
            clear_password: true,
            account_id: Some("praca-łódź".to_owned()),
            ..SaveCalDavConfigArgs::default()
        }),
    );
    assert_eq!(cleared_test.password, "");

    // Connection test with blank server_url omits stored password even if calendar_url matches.
    assert_eq!(
        resolve_caldav_test_config(
            &existing,
            Some(SaveCalDavConfigArgs {
                enabled: true,
                server_url: String::new(),
                calendar_url: "https://praca.example.org/dav/cal/".to_owned(),
                password: None,
                account_id: Some("praca-łódź".to_owned()),
                ..SaveCalDavConfigArgs::default()
            }),
        )
        .password,
        ""
    );

    // IPv6 host + port origin scoping works identically.
    let ipv6_existing = PersistedCalDavConfig {
        enabled: true,
        server_url: "https://[::1]:8443/dav/".to_owned(),
        password: "hasło-ipv6".to_owned(),
        ..PersistedCalDavConfig::default()
    };
    assert_eq!(
        merge_caldav_config(
            &ipv6_existing,
            SaveCalDavConfigArgs {
                enabled: true,
                server_url: "https://[::1]:8443/inny/".to_owned(),
                password: None,
                ..SaveCalDavConfigArgs::default()
            },
        )
        .password,
        "hasło-ipv6"
    );
    assert_eq!(
        merge_caldav_config(
            &ipv6_existing,
            SaveCalDavConfigArgs {
                enabled: true,
                server_url: "https://[::1]:9443/dav/".to_owned(),
                password: None,
                ..SaveCalDavConfigArgs::default()
            },
        )
        .password,
        ""
    );
}

#[test]
fn syncthing_merge_and_status_bind_api_key_to_origin() {
    struct RecordingSyncthingTransport {
        seen_api_keys: Rc<RefCell<Vec<(String, String)>>>,
    }

    impl HttpTransport for RecordingSyncthingTransport {
        fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
            let key = request
                .headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("X-API-Key"))
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            self.seen_api_keys
                .borrow_mut()
                .push((request.url.clone(), key));
            let body = if request.url.contains("/rest/system/connections") {
                b"{\"connections\":{}}".to_vec()
            } else {
                b"{\"state\":\"idle\",\"needBytes\":0,\"globalBytes\":100,\"errors\":0}".to_vec()
            };
            done(TransportResponse {
                status: 200,
                body,
                ..TransportResponse::default()
            });
        }
    }

    // Case 1: Stored on default Syncthing daemon (either blank or explicit `http://127.0.0.1:8384`).
    for stored_default_url in ["", "http://127.0.0.1:8384"] {
        let existing = PersistedSyncthingConfig {
            api_url: stored_default_url.to_owned(),
            api_key: "klucz-st-żółć".to_owned(),
            folder_id: "brulion-1".to_owned(),
        };

        for same_url in [
            "",
            "   ",
            "http://127.0.0.1:8384",
            "http://127.0.0.1:8384/",
            "HTTP://127.0.0.1:8384/rest/",
        ] {
            for input_key in [None, Some("   ".to_owned())] {
                let args = SaveSyncthingConfigArgs {
                    api_url: same_url.to_owned(),
                    api_key: input_key,
                    clear_api_key: false,
                    folder_id: "folder-żółć".to_owned(),
                };
                let merged = merge_syncthing_config(&existing, args.clone());
                assert_eq!(
                    merged.api_key, "klucz-st-żółć",
                    "merge must keep api_key for {stored_default_url:?} -> {same_url:?}"
                );
                assert_eq!(merged.folder_id, "folder-żółć");

                let status_cfg = resolve_syncthing_status_config(&existing, Some(args));
                assert_eq!(
                    status_cfg.api_key, "klucz-st-żółć",
                    "status must keep api_key for {stored_default_url:?} -> {same_url:?}"
                );
            }
        }
        assert_eq!(
            resolve_syncthing_status_config(&existing, None).api_key,
            "klucz-st-żółć"
        );

        for diff_url in [
            "https://127.0.0.1:8384",
            "http://127.0.0.1:9384",
            "http://localhost:8384",
            "http://nas.local:8384",
            "https://st.łąka.example:8443",
            "127.0.0.1:8384",
            "nie adres",
            "http://",
            "file:///etc/passwd",
            "ftp://127.0.0.1:8384",
            "javascript:alert(1)",
        ] {
            for input_key in [None, Some("   ".to_owned())] {
                let args = SaveSyncthingConfigArgs {
                    api_url: diff_url.to_owned(),
                    api_key: input_key,
                    clear_api_key: false,
                    folder_id: "folder-żółć".to_owned(),
                };
                let merged = merge_syncthing_config(&existing, args.clone());
                assert_eq!(
                    merged.api_key, "",
                    "merge must drop api_key for {stored_default_url:?} -> {diff_url:?}"
                );

                let status_cfg = resolve_syncthing_status_config(&existing, Some(args));
                assert_eq!(
                    status_cfg.api_key, "",
                    "status must omit api_key for {stored_default_url:?} -> {diff_url:?}"
                );
            }
        }
    }

    // Case 2: Stored on a custom HTTPS Syncthing server (`https://st.łąka.example:8443`).
    let custom = PersistedSyncthingConfig {
        api_url: "https://st.łąka.example:8443/gui/".to_owned(),
        api_key: "klucz-zdalny-ąćę".to_owned(),
        folder_id: "notatki".to_owned(),
    };
    for same_custom in [
        "https://st.łąka.example:8443",
        "https://ST.łąka.example:8443/inna/ścieżka/",
    ] {
        let args = SaveSyncthingConfigArgs {
            api_url: same_custom.to_owned(),
            api_key: None,
            clear_api_key: false,
            folder_id: "folder-żółć".to_owned(),
        };
        assert_eq!(
            merge_syncthing_config(&custom, args.clone()).api_key,
            "klucz-zdalny-ąćę"
        );
        assert_eq!(
            resolve_syncthing_status_config(&custom, Some(args)).api_key,
            "klucz-zdalny-ąćę"
        );
    }
    // Blank `api_url` resolves to `http://127.0.0.1:8384`, which differs from custom origin!
    for moved_custom in [
        "",
        "http://127.0.0.1:8384",
        "http://st.łąka.example:8443",
        "https://st.łąka.example:9443",
        "https://st.łąka.example.żółć.pl:8443",
        "nie adres",
        "file:///etc/passwd",
    ] {
        let args = SaveSyncthingConfigArgs {
            api_url: moved_custom.to_owned(),
            api_key: None,
            clear_api_key: false,
            folder_id: "folder-żółć".to_owned(),
        };
        assert_eq!(
            merge_syncthing_config(&custom, args.clone()).api_key,
            "",
            "merge must drop custom api_key for {moved_custom:?}"
        );
        assert_eq!(
            resolve_syncthing_status_config(&custom, Some(args)).api_key,
            "",
            "status must omit custom api_key for {moved_custom:?}"
        );
    }

    // Verify wire-level `X-API-Key` header is empty on unsaved different-origin status probe.
    let seen = Rc::new(RefCell::new(Vec::new()));
    let transport: Rc<dyn HttpTransport> = Rc::new(RecordingSyncthingTransport {
        seen_api_keys: Rc::clone(&seen),
    });
    let lp = SyncEventLoop::new();
    let counts = Rc::new(RefCell::new(SyncthingFileCounts::default()));
    let unsaved_moved_cfg = resolve_syncthing_status_config(
        &custom,
        Some(SaveSyncthingConfigArgs {
            api_url: "https://evil.example.net:8384".to_owned(),
            api_key: None,
            clear_api_key: false,
            folder_id: "folder-żółć".to_owned(),
        }),
    );
    let _ = query_syncthing_status_with_transport(
        &unsaved_moved_cfg,
        None,
        Rc::clone(&transport),
        &lp,
        &counts,
    );
    assert!(
        !seen.borrow().is_empty(),
        "expected Syncthing probe HTTP requests"
    );
    for (url, sent_key) in seen.borrow().iter() {
        assert!(
            url.starts_with("https://evil.example.net:8384/"),
            "unexpected request URL {url}"
        );
        assert_eq!(
            sent_key, "",
            "X-API-Key must not be leaked to unsaved server {url}"
        );
    }

    // Explicit replacement key and `clear_api_key` work as expected.
    let replaced = SaveSyncthingConfigArgs {
        api_url: "https://nowy.żółć.example:8384".to_owned(),
        api_key: Some("  nowy-klucz-żółć  ".to_owned()),
        clear_api_key: false,
        folder_id: "folder-żółć".to_owned(),
    };
    assert_eq!(
        merge_syncthing_config(&custom, replaced.clone()).api_key,
        "nowy-klucz-żółć"
    );
    assert_eq!(
        resolve_syncthing_status_config(&custom, Some(replaced)).api_key,
        "nowy-klucz-żółć"
    );

    let cleared = SaveSyncthingConfigArgs {
        api_url: custom.api_url.clone(),
        api_key: Some("ignored".to_owned()),
        clear_api_key: true,
        folder_id: "folder-żółć".to_owned(),
    };
    assert_eq!(merge_syncthing_config(&custom, cleared.clone()).api_key, "");
    assert_eq!(
        resolve_syncthing_status_config(&custom, Some(cleared)).api_key,
        ""
    );

    // Malformed stored `existing` must never preserve or send `api_key`.
    for bad in [
        "nie adres",
        "127.0.0.1:8384",
        "file:///etc/passwd",
        "ftp://127.0.0.1:8384",
    ] {
        let malformed = PersistedSyncthingConfig {
            api_url: bad.to_owned(),
            api_key: "wyciek-klucza".to_owned(),
            folder_id: "brulion-1".to_owned(),
        };
        let same_bad = SaveSyncthingConfigArgs {
            api_url: bad.to_owned(),
            api_key: None,
            clear_api_key: false,
            folder_id: "brulion-1".to_owned(),
        };
        assert_eq!(
            merge_syncthing_config(&malformed, same_bad.clone()).api_key,
            "",
            "malformed stored api_url {bad:?} must not keep api_key on merge"
        );
        assert_eq!(
            resolve_syncthing_status_config(&malformed, Some(same_bad)).api_key,
            "",
            "malformed stored api_url {bad:?} must not send api_key on draft status"
        );
        assert_eq!(
            resolve_syncthing_status_config(&malformed, None).api_key,
            "",
            "malformed stored api_url {bad:?} must not send api_key on saved status"
        );
    }
}
