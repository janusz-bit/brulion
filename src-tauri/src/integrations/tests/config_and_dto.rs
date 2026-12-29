//! Tests for integration DTO secret redaction, config merging, and URL validation.

use std::collections::HashMap;

use brulion_sync::syncthing::syncthing_default_url;

use crate::paths::{
    GitHostKind, PersistedCalDavAccount, PersistedCalDavConfig, PersistedGitHubConfig,
    PersistedSyncthingConfig,
};

use super::super::config::{
    merge_caldav_config, merge_github_config, merge_syncthing_config, resolve_git_server_url,
    validate_caldav_config, validate_github_config, validate_http_url, validate_syncthing_config,
};
use super::super::dto::{
    CalDavConfigDto, GitHubConfigDto, SaveCalDavAccountArgs, SaveCalDavConfigArgs,
    SaveGitHubConfigArgs, SaveSyncthingConfigArgs, SyncthingConfigDto,
};

#[test]
fn dto_and_args_redact_secrets_and_preserve_on_merge() {
    let gh = PersistedGitHubConfig {
        host_kind: GitHostKind::Github,
        api_base_url: String::new(),
        owner: "jan".to_owned(),
        repo: "notes".to_owned(),
        branch: "main".to_owned(),
        subdir: "vault".to_owned(),
        token: "ghp_secret_token_xyz".to_owned(),
        auto_pull_on_open: true,
        commit_author_name: "Jan".to_owned(),
        commit_author_email: "jan@example.org".to_owned(),
        last_synced_at: "14:20".to_owned(),
        last_commit_sha: "0123456789abcdef".to_owned(),
    };
    let gh_dto = GitHubConfigDto::from(&gh);
    assert!(gh_dto.has_token);
    let gh_json = serde_json::to_string(&gh_dto).unwrap();
    assert!(!gh_json.contains("ghp_secret_token_xyz"));
    assert!(gh_json.contains("\"hasToken\":true"));

    let preserved_gh = merge_github_config(
        &gh,
        SaveGitHubConfigArgs {
            host_kind: GitHostKind::Github,
            api_base_url: "https://api.github.com".to_owned(),
            owner: "jan".to_owned(),
            repo: "wiki".to_owned(),
            branch: "main".to_owned(),
            subdir: String::new(),
            token: None,
            clear_token: false,
            auto_pull_on_open: false,
            commit_author_name: String::new(),
            commit_author_email: String::new(),
        },
    );
    assert_eq!(preserved_gh.token, "ghp_secret_token_xyz");
    assert_eq!(preserved_gh.last_commit_sha, "0123456789abcdef");

    let moved_gh = merge_github_config(
        &gh,
        SaveGitHubConfigArgs {
            host_kind: GitHostKind::Gitlab,
            api_base_url: "https://gitlab.example.com".to_owned(),
            owner: "team/sub".to_owned(),
            repo: "wiki".to_owned(),
            branch: "main".to_owned(),
            subdir: String::new(),
            token: None,
            clear_token: false,
            auto_pull_on_open: false,
            commit_author_name: String::new(),
            commit_author_email: String::new(),
        },
    );
    assert!(moved_gh.token.is_empty());
    assert_eq!(moved_gh.last_commit_sha, "0123456789abcdef");

    let cleared_gh = merge_github_config(
        &gh,
        SaveGitHubConfigArgs {
            clear_token: true,
            ..SaveGitHubConfigArgs::default()
        },
    );
    assert!(cleared_gh.token.is_empty());

    let caldav = PersistedCalDavConfig {
        enabled: true,
        server_url: "https://dav.example.org".to_owned(),
        username: "jan".to_owned(),
        password: "caldav-app-password".to_owned(),
        email_addresses: vec!["jan@example.org".to_owned()],
        calendar_url: "https://dav.example.org/calendars/jan/home/".to_owned(),
        task_list_url: "https://dav.example.org/calendars/jan/tasks/".to_owned(),
        ics_feed_urls: vec!["https://example.org/holidays.ics".to_owned()],
        sync_tasks_bidirectional: true,
        alarms_enabled: true,
        extra_accounts: Vec::new(),
        last_synced_at: "14:22".to_owned(),
    };
    let caldav_dto = CalDavConfigDto::from(&caldav);
    let caldav_json = serde_json::to_string(&caldav_dto).unwrap();
    assert!(caldav_dto.has_password);
    assert!(!caldav_json.contains("caldav-app-password"));
    assert!(caldav_json.contains("\"hasPassword\":true"));

    let st = PersistedSyncthingConfig {
        api_url: "http://127.0.0.1:8384".to_owned(),
        api_key: "st-super-secret-key".to_owned(),
        folder_id: "brulion-1".to_owned(),
    };
    let st_dto = SyncthingConfigDto::from_config(&st, true);
    let st_json = serde_json::to_string(&st_dto).unwrap();
    assert!(st_dto.has_api_key);
    assert!(st_dto.has_stignore);
    assert!(!st_json.contains("st-super-secret-key"));
    assert!(st_json.contains("\"hasApiKey\":true"));

    let args_debug = format!(
        "{:?} {:?} {:?}",
        SaveGitHubConfigArgs {
            token: Some("ghp_secret_token_xyz".to_owned()),
            ..SaveGitHubConfigArgs::default()
        },
        SaveCalDavConfigArgs {
            password: Some("caldav-app-password".to_owned()),
            ..SaveCalDavConfigArgs::default()
        },
        SaveSyncthingConfigArgs {
            api_key: Some("st-super-secret-key".to_owned()),
            ..SaveSyncthingConfigArgs::default()
        }
    );
    assert!(!args_debug.contains("ghp_secret_token_xyz"));
    assert!(!args_debug.contains("caldav-app-password"));
    assert!(!args_debug.contains("st-super-secret-key"));
}

#[test]
fn validate_http_url_accepts_http_and_rejects_other_schemes() {
    assert_eq!(
        validate_http_url("  https://dav.example.org/remote.php/// ", "X").unwrap(),
        "https://dav.example.org/remote.php"
    );
    assert_eq!(
        validate_http_url("dav.example.org/cal", "X").unwrap(),
        "https://dav.example.org/cal"
    );
    assert_eq!(
        validate_http_url("//dav.example.org", "X").unwrap(),
        "https://dav.example.org"
    );
    assert_eq!(
        validate_http_url("http://127.0.0.1:8384/", "X").unwrap(),
        "http://127.0.0.1:8384"
    );
    assert_eq!(
        validate_http_url("https://zażółć.example.pl/kalendarz", "X").unwrap(),
        "https://zażółć.example.pl/kalendarz"
    );
    assert_eq!(
        validate_http_url("   ", "Adres").unwrap_err(),
        "Adres is required"
    );
    for bad in [
        "file:/etc/passwd",
        "FTP:host",
        "javascript:alert(1)",
        "data:text/html,x",
    ] {
        assert_eq!(
            validate_http_url(bad, "Adres").unwrap_err(),
            "Adres: only https:// and http:// URLs are allowed",
            "{bad}"
        );
    }
    for bad in [
        "file:///etc/passwd",
        "ftp://example.org",
        "ws://example.org",
    ] {
        assert!(
            validate_http_url(bad, "Adres")
                .unwrap_err()
                .starts_with("Unsupported URL scheme"),
            "{bad}"
        );
    }
    assert!(validate_http_url("https://", "Adres").is_err());
    assert!(
        validate_http_url("https://exa mple.org", "Adres")
            .unwrap_err()
            .starts_with("Invalid Adres")
    );
}

fn gh_cfg(kind: GitHostKind, api: &str, owner: &str, repo: &str) -> PersistedGitHubConfig {
    PersistedGitHubConfig {
        host_kind: kind,
        api_base_url: api.to_owned(),
        owner: owner.to_owned(),
        repo: repo.to_owned(),
        branch: "main".to_owned(),
        ..PersistedGitHubConfig::default()
    }
}

#[test]
fn resolve_git_server_url_strips_api_prefixes_and_defaults_per_host() {
    let url = |cfg: &PersistedGitHubConfig| resolve_git_server_url(cfg).map(|u| u.to_encoded());
    assert_eq!(
        url(&gh_cfg(GitHostKind::Github, "", "jan", "r")).unwrap(),
        "https://github.com"
    );
    // GitHub ignores a (valid) custom address but still refuses a bad one.
    assert_eq!(
        url(&gh_cfg(
            GitHostKind::Github,
            "https://ghe.example.org/api/v3",
            "jan",
            "r"
        ))
        .unwrap(),
        "https://github.com"
    );
    assert!(url(&gh_cfg(GitHostKind::Github, "ftp://x", "jan", "r")).is_err());
    assert_eq!(
        url(&gh_cfg(GitHostKind::Gitlab, "", "jan", "r")).unwrap(),
        "https://gitlab.com"
    );
    assert_eq!(
        url(&gh_cfg(GitHostKind::Forgejo, "", "jan", "r")).unwrap(),
        "https://codeberg.org"
    );
    assert_eq!(
        url(&gh_cfg(
            GitHostKind::Gitlab,
            "git.example.org/api/v4/",
            "jan",
            "r"
        ))
        .unwrap(),
        "https://git.example.org"
    );
    assert_eq!(
        url(&gh_cfg(
            GitHostKind::Forgejo,
            "https://forgejo.example.org/sub/api/v1",
            "jan",
            "r"
        ))
        .unwrap(),
        "https://forgejo.example.org/sub"
    );
    // The other host's prefix is not stripped.
    assert_eq!(
        url(&gh_cfg(
            GitHostKind::Gitlab,
            "https://git.example.org/api/v1",
            "jan",
            "r"
        ))
        .unwrap(),
        "https://git.example.org/api/v1"
    );
    assert!(
        url(&gh_cfg(
            GitHostKind::Forgejo,
            "javascript:alert(1)",
            "jan",
            "r"
        ))
        .is_err()
    );
}

#[test]
fn validate_github_config_checks_names_per_host() {
    let ok = |cfg: PersistedGitHubConfig| validate_github_config(&cfg, true);
    assert!(validate_github_config(&gh_cfg(GitHostKind::Github, "", "", ""), false).is_ok());
    assert_eq!(
        ok(gh_cfg(GitHostKind::Github, "", "", "notatki")).unwrap_err(),
        "Repository owner / namespace is required"
    );
    assert_eq!(
        ok(gh_cfg(GitHostKind::Github, "", "jan", "  ")).unwrap_err(),
        "Repository name is required"
    );
    // Not required, yet half filled in: still checked.
    assert_eq!(
        validate_github_config(&gh_cfg(GitHostKind::Github, "", "jan", ""), false).unwrap_err(),
        "Repository name is required"
    );
    assert_eq!(
        ok(gh_cfg(GitHostKind::Github, "", "jan kowalski", "r")).unwrap_err(),
        "Invalid GitHub owner name"
    );
    assert_eq!(
        ok(gh_cfg(GitHostKind::Github, "", "jan", "notatki/x")).unwrap_err(),
        "Invalid GitHub repository name"
    );
    assert!(
        ok(gh_cfg(
            GitHostKind::Gitlab,
            "",
            "grupa/podgrupa/zespół",
            "notatki"
        ))
        .is_ok()
    );
    for owner in ["grupa//x", "grupa/../x", "grupa/./x", "grupa\\x"] {
        assert_eq!(
            ok(gh_cfg(GitHostKind::Gitlab, "", owner, "r")).unwrap_err(),
            "Invalid GitLab group/owner path",
            "{owner}"
        );
    }
    for repo in ["a/b", "a\\b", ".", ".."] {
        assert_eq!(
            ok(gh_cfg(GitHostKind::Gitlab, "", "g", repo)).unwrap_err(),
            "Invalid GitLab repository name",
            "{repo}"
        );
        assert_eq!(
            ok(gh_cfg(GitHostKind::Forgejo, "", "g", repo)).unwrap_err(),
            "Invalid Forgejo/Codeberg repository name",
            "{repo}"
        );
    }
    for owner in ["a/b", "a\\b", ".", ".."] {
        assert_eq!(
            ok(gh_cfg(GitHostKind::Forgejo, "", owner, "r")).unwrap_err(),
            "Invalid Forgejo/Codeberg owner name",
            "{owner}"
        );
    }
    let mut cfg = gh_cfg(GitHostKind::Github, "", "jan", "notatki");
    cfg.branch = "zła..gałąź".to_owned();
    assert_eq!(
        ok(cfg.clone()).unwrap_err(),
        "Invalid Git branch name 'zła..gałąź'"
    );
    cfg.branch = String::new();
    assert!(ok(cfg.clone()).is_ok());
    cfg.subdir = "Notatki/Żółwie".to_owned();
    assert!(ok(cfg.clone()).is_ok());
    for subdir in ["../x", "a/../b", "a\\b", "./a"] {
        cfg.subdir = subdir.to_owned();
        assert_eq!(
            ok(cfg.clone()).unwrap_err(),
            "Repository subfolder must not contain '.', '..', or backslashes",
            "{subdir}"
        );
    }
    // A bad API address of a non-GitHub host fails before the names are looked at.
    assert!(
        ok(gh_cfg(GitHostKind::Gitlab, "file:///etc", "", ""))
            .unwrap_err()
            .starts_with("Unsupported URL scheme")
    );
}

#[test]
fn merge_configs_trim_preserve_and_clear_secrets() {
    let existing = PersistedGitHubConfig {
        token: "stary-token".to_owned(),
        last_synced_at: "12:00".to_owned(),
        last_commit_sha: "sha-ą".to_owned(),
        ..gh_cfg(GitHostKind::Github, "", "jan", "notatki")
    };
    let merged = merge_github_config(
        &existing,
        SaveGitHubConfigArgs {
            host_kind: GitHostKind::Gitlab,
            api_base_url: " https://git.example.org/api/v4/ ".to_owned(),
            owner: " /grupa/zespół/ ".to_owned(),
            repo: " /notatki/ ".to_owned(),
            branch: " główna ".to_owned(),
            subdir: " Notatki ".to_owned(),
            token: Some("  nowy-token  ".to_owned()),
            commit_author_name: " Jan Kowalski ".to_owned(),
            commit_author_email: " jan@example.org ".to_owned(),
            ..SaveGitHubConfigArgs::default()
        },
    );
    assert_eq!(merged.token, "nowy-token");
    assert_eq!(merged.api_base_url, "https://git.example.org/api/v4");
    assert_eq!(merged.owner, "grupa/zespół");
    assert_eq!(merged.repo, "notatki");
    assert_eq!(merged.branch, "główna");
    assert_eq!(merged.subdir, "Notatki");
    assert_eq!(merged.commit_author_name, "Jan Kowalski");
    assert_eq!(merged.last_synced_at, "12:00");
    assert_eq!(merged.last_commit_sha, "sha-ą");
    let kept = merge_github_config(
        &existing,
        SaveGitHubConfigArgs {
            token: Some("   ".to_owned()),
            ..SaveGitHubConfigArgs::default()
        },
    );
    assert_eq!(kept.token, "stary-token");
    let cleared = merge_github_config(
        &existing,
        SaveGitHubConfigArgs {
            token: Some("nowy".to_owned()),
            clear_token: true,
            ..SaveGitHubConfigArgs::default()
        },
    );
    assert_eq!(cleared.token, "");

    let st = PersistedSyncthingConfig {
        api_url: "http://127.0.0.1:8384".to_owned(),
        api_key: "klucz".to_owned(),
        folder_id: "notatki".to_owned(),
    };
    let merged = merge_syncthing_config(
        &st,
        SaveSyncthingConfigArgs {
            api_url: "  ".to_owned(),
            api_key: Some("  ".to_owned()),
            folder_id: " folder-ż ".to_owned(),
            ..SaveSyncthingConfigArgs::default()
        },
    );
    assert_eq!(merged.api_key, "klucz");
    assert_eq!(merged.api_url, syncthing_default_url());
    assert_eq!(merged.folder_id, "folder-ż");
    let merged = merge_syncthing_config(
        &st,
        SaveSyncthingConfigArgs {
            api_url: "http://nas.local:8384///".to_owned(),
            api_key: Some(" nowy-klucz ".to_owned()),
            ..SaveSyncthingConfigArgs::default()
        },
    );
    assert_eq!(merged.api_key, "nowy-klucz");
    assert_eq!(merged.api_url, "http://nas.local:8384");
    let cleared = merge_syncthing_config(
        &st,
        SaveSyncthingConfigArgs {
            api_key: Some("nowy".to_owned()),
            clear_api_key: true,
            ..SaveSyncthingConfigArgs::default()
        },
    );
    assert_eq!(cleared.api_key, "");
}

pub(super) fn caldav_account(id: &str, password: &str) -> PersistedCalDavAccount {
    PersistedCalDavAccount {
        id: id.to_owned(),
        label: format!("Konto {id}"),
        enabled: true,
        server_url: format!("https://{id}.example.org"),
        username: format!("jan@{id}.example.org"),
        password: password.to_owned(),
        email_addresses: Vec::new(),
        calendar_url: format!("https://{id}.example.org/cal/jan/"),
        calendar_name: String::new(),
        task_list_url: String::new(),
        sync_tasks_bidirectional: false,
        alarms_enabled: true,
    }
}

fn account_args(id: &str, password: Option<&str>, clear: bool) -> SaveCalDavAccountArgs {
    let a = caldav_account(id.trim(), "");
    SaveCalDavAccountArgs {
        id: id.to_owned(),
        label: a.label,
        enabled: true,
        server_url: a.server_url,
        username: a.username,
        password: password.map(str::to_owned),
        clear_password: clear,
        email_addresses: Vec::new(),
        calendar_url: a.calendar_url,
        calendar_name: String::new(),
        task_list_url: String::new(),
        sync_tasks_bidirectional: false,
        alarms_enabled: true,
    }
}

#[test]
fn merge_caldav_config_keeps_each_accounts_password_by_id() {
    let existing = PersistedCalDavConfig {
        server_url: "https://dav.example.org".to_owned(),
        password: "hasło-główne".to_owned(),
        email_addresses: vec!["jan@example.org".to_owned()],
        alarms_enabled: false,
        extra_accounts: vec![
            caldav_account("praca", "hasło-praca"),
            caldav_account("dom", "hasło-dom"),
        ],
        last_synced_at: "07:15".to_owned(),
        ..PersistedCalDavConfig::default()
    };
    let merged = merge_caldav_config(
        &existing,
        SaveCalDavConfigArgs {
            server_url: "https://dav.example.org".to_owned(),
            password: Some(String::new()),
            extra_accounts: Some(vec![
                account_args(" praca ", None, false),
                account_args("dom", Some(""), true),
                account_args("nowe", None, false),
                account_args("", Some("tajne-źdźbło"), false),
            ]),
            ..SaveCalDavConfigArgs::default()
        },
    );
    assert_eq!(merged.password, "hasło-główne");
    assert_eq!(merged.email_addresses, vec!["jan@example.org".to_owned()]);
    assert!(!merged.alarms_enabled);
    assert_eq!(merged.last_synced_at, "07:15");
    let by_id: HashMap<&str, &str> = merged
        .extra_accounts
        .iter()
        .map(|a| (a.id.as_str(), a.password.as_str()))
        .collect();
    assert_eq!(by_id["praca"], "hasło-praca");
    assert_eq!(by_id["dom"], "");
    assert_eq!(by_id["nowe"], "");
    let generated = merged
        .extra_accounts
        .iter()
        .find(|a| a.id.starts_with("acct-"))
        .expect("generated id");
    assert_eq!(generated.password, "tajne-źdźbło");

    // `None` keeps the accounts; an explicit list replaces them.
    let kept = merge_caldav_config(&existing, SaveCalDavConfigArgs::default());
    assert_eq!(kept.extra_accounts.len(), 2);
    let none = merge_caldav_config(
        &existing,
        SaveCalDavConfigArgs {
            extra_accounts: Some(Vec::new()),
            clear_password: true,
            alarms_enabled: Some(true),
            email_addresses: Some(vec![" mailto:Zofia@Example.org ".to_owned()]),
            ..SaveCalDavConfigArgs::default()
        },
    );
    assert!(none.extra_accounts.is_empty());
    assert_eq!(none.password, "");
    assert!(none.alarms_enabled);
    assert_eq!(none.email_addresses, vec!["zofia@example.org".to_owned()]);
}

#[test]
fn validate_caldav_and_syncthing_configs_reject_bad_addresses() {
    let mut cfg = PersistedCalDavConfig {
        server_url: "https://dav.example.org".to_owned(),
        calendar_url: "dav.example.org/cal/jan/".to_owned(),
        ics_feed_urls: vec![
            "  ".to_owned(),
            "webcal://example.org/święta.ics".to_owned(),
        ],
        extra_accounts: vec![caldav_account("praca", "")],
        ..PersistedCalDavConfig::default()
    };
    assert!(validate_caldav_config(&cfg).is_ok());
    assert!(validate_caldav_config(&PersistedCalDavConfig::default()).is_ok());
    cfg.task_list_url = "file:///etc/zadania".to_owned();
    assert!(
        validate_caldav_config(&cfg)
            .unwrap_err()
            .starts_with("Unsupported URL scheme")
    );
    cfg.task_list_url.clear();
    cfg.extra_accounts[0].calendar_url = "javascript:alert(1)".to_owned();
    assert_eq!(
        validate_caldav_config(&cfg).unwrap_err(),
        "CalDAV account calendar URL: only https:// and http:// URLs are allowed"
    );
    cfg.extra_accounts[0].calendar_url.clear();
    cfg.ics_feed_urls.push("ftp://example.org/x.ics".to_owned());
    assert!(
        validate_caldav_config(&cfg)
            .unwrap_err()
            .starts_with("Invalid ICS feed URL 'ftp://example.org/x.ics'")
    );

    let st = |url: &str| {
        validate_syncthing_config(&PersistedSyncthingConfig {
            api_url: url.to_owned(),
            ..PersistedSyncthingConfig::default()
        })
    };
    assert_eq!(
        st("").unwrap(),
        syncthing_default_url().trim_end_matches('/')
    );
    assert_eq!(
        st(" http://nas.local:8384/ ").unwrap(),
        "http://nas.local:8384"
    );
    assert_eq!(st("nas.local:8384").unwrap(), "https://nas.local:8384");
    assert!(st("ftp://nas.local").is_err());
    assert!(st("file:/rest").is_err());
}
