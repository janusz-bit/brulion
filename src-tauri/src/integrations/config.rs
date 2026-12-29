//! Configuration merging, origin-bound secret preservation, and URL validation.

use brulion_caldav::feed::feed_url;
use brulion_github::address::{
    is_valid_branch_name, is_valid_owner, is_valid_repo_name, normalize_folder,
};
use brulion_github::hostaddress::HostKind;
use brulion_qurl::{ParsingMode, Url as QUrl};
use brulion_sync::syncthing::syncthing_default_url;
use tauri_plugin_http::reqwest;

use crate::paths::{
    GitHostKind, PersistedCalDavAccount, PersistedCalDavConfig, PersistedGitHubConfig,
    PersistedSyncthingConfig,
};

use super::dto::{SaveCalDavConfigArgs, SaveGitHubConfigArgs, SaveSyncthingConfigArgs};

/// Default GitHub REST API base URL used when `PersistedGitHubConfig::api_base_url` is blank.
const DEFAULT_GITHUB_API_URL: &str = "https://api.github.com";

/// Returns the normalized ASCII origin (`scheme://host[:port]`) of an `http://` or `https://`
/// URL, or `None` for empty, malformed, schemeless, or non-HTTP(S) addresses.
pub(crate) fn http_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = reqwest::Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    if parsed.host_str().is_none_or(str::is_empty) || !parsed.origin().is_tuple() {
        return None;
    }
    Some(parsed.origin().ascii_serialization())
}

/// Returns the `(host_kind, normalized_origin)` secret binding for a Git host configuration, or
/// `None` when `api_base_url` is malformed or uses a non-HTTP(S) scheme.
pub(super) fn git_token_destination(
    host_kind: GitHostKind,
    api_base_url: &str,
) -> Option<(GitHostKind, String)> {
    let trimmed = api_base_url.trim();
    let effective = if trimmed.is_empty() {
        match host_kind {
            GitHostKind::Github => DEFAULT_GITHUB_API_URL,
            GitHostKind::Gitlab | GitHostKind::Forgejo => host_kind.default_server_url(),
        }
    } else {
        trimmed
    };
    http_origin(effective).map(|origin| (host_kind, origin))
}

/// Returns the normalized HTTP(S) origin a CalDAV account password is bound to: `server_url`,
/// falling back to `calendar_url` or `task_list_url` only when `server_url` is blank (matching
/// `push_account_collections` and `browserParity.ts`).
pub(super) fn caldav_account_destination(
    server_url: &str,
    calendar_url: &str,
    task_list_url: &str,
) -> Option<String> {
    let target = [server_url, calendar_url, task_list_url]
        .into_iter()
        .map(str::trim)
        .find(|s| !s.is_empty())?;
    http_origin(target)
}

/// Resolves a CalDAV account password, carrying over `stored_password` only when both the stored
/// and target destinations resolve to the same valid HTTP(S) origin.
pub(super) fn resolve_caldav_password(
    stored_destination: Option<String>,
    target_destination: Option<String>,
    stored_password: &str,
    input_password: Option<String>,
    clear_password: bool,
) -> String {
    if clear_password {
        return String::new();
    }
    if let Some(pwd) = input_password
        && !pwd.is_empty()
    {
        return pwd;
    }
    if stored_destination.is_some() && stored_destination == target_destination {
        stored_password.to_owned()
    } else {
        String::new()
    }
}

/// Merges a UI update into `existing`, preserving the stored GitHub/GitLab/Forgejo token only
/// when `args` targets the same `(host_kind, origin)` and no replacement or `clear_token` is set.
pub fn merge_github_config(
    existing: &PersistedGitHubConfig,
    args: SaveGitHubConfigArgs,
) -> PersistedGitHubConfig {
    let same_destination = matches!(
        (
            git_token_destination(existing.host_kind, &existing.api_base_url),
            git_token_destination(args.host_kind, &args.api_base_url),
        ),
        (Some(prev), Some(next)) if prev == next
    );
    let token = if args.clear_token {
        String::new()
    } else {
        match args.token {
            Some(tok) if !tok.trim().is_empty() => tok.trim().to_owned(),
            _ if same_destination => existing.token.clone(),
            _ => String::new(),
        }
    };
    let mut merged = PersistedGitHubConfig {
        host_kind: args.host_kind,
        api_base_url: args.api_base_url,
        owner: args.owner,
        repo: args.repo,
        branch: args.branch,
        subdir: args.subdir,
        token,
        auto_pull_on_open: args.auto_pull_on_open,
        commit_author_name: args.commit_author_name,
        commit_author_email: args.commit_author_email,
        last_synced_at: existing.last_synced_at.clone(),
        last_commit_sha: existing.last_commit_sha.clone(),
    };
    merged.normalize();
    merged
}

/// Merges a UI update into `existing`, preserving stored CalDAV passwords (primary and each extra
/// account by `id`) only when the destination origin stays the same and `clear_password` is not
/// set.
pub fn merge_caldav_config(
    existing: &PersistedCalDavConfig,
    args: SaveCalDavConfigArgs,
) -> PersistedCalDavConfig {
    let password = resolve_caldav_password(
        caldav_account_destination(
            &existing.server_url,
            &existing.calendar_url,
            &existing.task_list_url,
        ),
        caldav_account_destination(&args.server_url, &args.calendar_url, &args.task_list_url),
        &existing.password,
        args.password,
        args.clear_password,
    );
    let extra_accounts = match args.extra_accounts {
        Some(list) => list
            .into_iter()
            .map(|acct| {
                let acct_id = acct.id.trim();
                let prev = existing
                    .extra_accounts
                    .iter()
                    .find(|e| !acct_id.is_empty() && e.id.trim() == acct_id);
                let acct_password = resolve_caldav_password(
                    prev.and_then(|p| {
                        caldav_account_destination(&p.server_url, &p.calendar_url, &p.task_list_url)
                    }),
                    caldav_account_destination(
                        &acct.server_url,
                        &acct.calendar_url,
                        &acct.task_list_url,
                    ),
                    prev.map_or("", |p| p.password.as_str()),
                    acct.password,
                    acct.clear_password,
                );
                PersistedCalDavAccount {
                    id: acct.id,
                    label: acct.label,
                    enabled: acct.enabled,
                    server_url: acct.server_url,
                    username: acct.username,
                    password: acct_password,
                    email_addresses: acct.email_addresses,
                    calendar_url: acct.calendar_url,
                    calendar_name: acct.calendar_name,
                    task_list_url: acct.task_list_url,
                    sync_tasks_bidirectional: acct.sync_tasks_bidirectional,
                    alarms_enabled: acct.alarms_enabled,
                }
            })
            .collect(),
        None => existing.extra_accounts.clone(),
    };
    let mut merged = PersistedCalDavConfig {
        enabled: args.enabled,
        server_url: args.server_url,
        username: args.username,
        password,
        email_addresses: args
            .email_addresses
            .unwrap_or_else(|| existing.email_addresses.clone()),
        calendar_url: args.calendar_url,
        task_list_url: args.task_list_url,
        ics_feed_urls: args.ics_feed_urls,
        sync_tasks_bidirectional: args.sync_tasks_bidirectional,
        alarms_enabled: args.alarms_enabled.unwrap_or(existing.alarms_enabled),
        extra_accounts,
        last_synced_at: existing.last_synced_at.clone(),
    };
    merged.normalize();
    merged
}

/// Returns the normalized HTTP(S) origin a Syncthing REST API key is bound to (resolving a blank
/// `api_url` to [`syncthing_default_url`]), or `None` when `api_url` is malformed, schemeless, or
/// uses a non-HTTP(S) scheme.
pub(super) fn syncthing_api_destination(api_url: &str) -> Option<String> {
    let trimmed = api_url.trim();
    if trimmed.is_empty() {
        let default_url = syncthing_default_url();
        http_origin(&default_url)
    } else {
        http_origin(trimmed)
    }
}

/// Merges a UI update into `existing`, preserving the stored Syncthing API key only when `args`
/// targets the same HTTP(S) origin (resolving a blank `api_url` to [`syncthing_default_url`]) and
/// no replacement or `clear_api_key` is set.
pub fn merge_syncthing_config(
    existing: &PersistedSyncthingConfig,
    args: SaveSyncthingConfigArgs,
) -> PersistedSyncthingConfig {
    let same_destination = matches!(
        (
            syncthing_api_destination(&existing.api_url),
            syncthing_api_destination(&args.api_url),
        ),
        (Some(prev), Some(next)) if prev == next
    );
    let api_key = if args.clear_api_key {
        String::new()
    } else {
        match args.api_key {
            Some(key) if !key.trim().is_empty() => key.trim().to_owned(),
            _ if same_destination => existing.api_key.clone(),
            _ => String::new(),
        }
    };
    let mut merged = PersistedSyncthingConfig {
        api_url: args.api_url,
        api_key,
        folder_id: args.folder_id,
    };
    merged.normalize();
    merged
}

/// Validates an HTTP/HTTPS URL and returns a cleaned string (rejecting `file://`, `ftp://`,
/// `javascript:`, etc.).
pub fn validate_http_url(raw: &str, label: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{label} is required"));
    }
    let lowered = trimmed.to_ascii_lowercase();
    if !trimmed.contains("://")
        && (lowered.starts_with("file:")
            || lowered.starts_with("ftp:")
            || lowered.starts_with("javascript:")
            || lowered.starts_with("data:"))
    {
        return Err(format!(
            "{label}: only https:// and http:// URLs are allowed"
        ));
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("https://{}", trimmed.trim_start_matches('/'))
    };
    let parsed = reqwest::Url::parse(&with_scheme).map_err(|e| format!("Invalid {label} ({e})"))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(format!(
            "Unsupported URL scheme '{}': only https:// and http:// are allowed",
            parsed.scheme()
        ));
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err(format!("{label} must include a host name"));
    }
    Ok(with_scheme.trim_end_matches('/').to_owned())
}

/// Converts [`GitHostKind`] to [`brulion_github::hostaddress::HostKind`].
pub const fn to_brulion_host_kind(kind: GitHostKind) -> HostKind {
    match kind {
        GitHostKind::Github => HostKind::GitHub,
        GitHostKind::Gitlab => HostKind::GitLab,
        GitHostKind::Forgejo => HostKind::Forgejo,
    }
}

/// Resolves the normalized base server [`QUrl`] for GitHub, GitLab, or Forgejo/Codeberg.
///
/// Strips trailing `/api/v4` (GitLab) or `/api/v1` (Forgejo) when entered by the user because
/// [`brulion_github::RestHost`] appends the API prefix automatically.
pub fn resolve_git_server_url(cfg: &PersistedGitHubConfig) -> Result<QUrl, String> {
    if cfg.host_kind == GitHostKind::Github {
        if !cfg.api_base_url.trim().is_empty() {
            validate_http_url(&cfg.api_base_url, "API base URL")?;
        }
        return Ok(QUrl::new("https://github.com"));
    }

    let raw = if cfg.api_base_url.trim().is_empty() {
        cfg.host_kind.default_server_url().to_owned()
    } else {
        validate_http_url(&cfg.api_base_url, "API base URL")?
    };

    let stripped = match cfg.host_kind {
        GitHostKind::Gitlab => raw
            .strip_suffix("/api/v4")
            .unwrap_or(&raw)
            .trim_end_matches('/'),
        GitHostKind::Forgejo => raw
            .strip_suffix("/api/v1")
            .unwrap_or(&raw)
            .trim_end_matches('/'),
        GitHostKind::Github => raw.as_str(),
    };
    let parsed = QUrl::parse(stripped, ParsingMode::Tolerant);
    if !parsed.is_valid() || parsed.host().is_empty() {
        return Err("API base URL is invalid".to_owned());
    }
    Ok(parsed)
}

/// Validates a Git repository sync configuration before saving or connecting.
pub fn validate_github_config(
    cfg: &PersistedGitHubConfig,
    require_repo: bool,
) -> Result<(), String> {
    if !cfg.api_base_url.trim().is_empty() || cfg.host_kind != GitHostKind::Github {
        resolve_git_server_url(cfg)?;
    }

    let owner = cfg.owner.trim();
    let repo = cfg.repo.trim();
    if require_repo || !owner.is_empty() || !repo.is_empty() {
        if owner.is_empty() {
            return Err("Repository owner / namespace is required".to_owned());
        }
        if repo.is_empty() {
            return Err("Repository name is required".to_owned());
        }
        match cfg.host_kind {
            GitHostKind::Github => {
                if !is_valid_owner(owner) {
                    return Err("Invalid GitHub owner name".to_owned());
                }
                if !is_valid_repo_name(repo) {
                    return Err("Invalid GitHub repository name".to_owned());
                }
            }
            GitHostKind::Gitlab => {
                if owner
                    .split('/')
                    .any(|seg| seg.is_empty() || seg == "." || seg == ".." || seg.contains('\\'))
                {
                    return Err("Invalid GitLab group/owner path".to_owned());
                }
                if repo.contains('/') || repo.contains('\\') || repo == "." || repo == ".." {
                    return Err("Invalid GitLab repository name".to_owned());
                }
            }
            GitHostKind::Forgejo => {
                if owner.contains('/') || owner.contains('\\') || owner == "." || owner == ".." {
                    return Err("Invalid Forgejo/Codeberg owner name".to_owned());
                }
                if repo.contains('/') || repo.contains('\\') || repo == "." || repo == ".." {
                    return Err("Invalid Forgejo/Codeberg repository name".to_owned());
                }
            }
        }
    }

    if !cfg.branch.trim().is_empty() && !is_valid_branch_name(cfg.branch.trim()) {
        return Err(format!("Invalid Git branch name '{}'", cfg.branch.trim()));
    }

    if !cfg.subdir.trim().is_empty() && normalize_folder(&cfg.subdir).is_none() {
        return Err("Repository subfolder must not contain '.', '..', or backslashes".to_owned());
    }

    Ok(())
}

/// Validates a CalDAV / ICS configuration before saving.
pub fn validate_caldav_config(cfg: &PersistedCalDavConfig) -> Result<(), String> {
    if !cfg.server_url.trim().is_empty() {
        validate_http_url(&cfg.server_url, "CalDAV server URL")?;
    }
    if !cfg.calendar_url.trim().is_empty() {
        validate_http_url(&cfg.calendar_url, "Calendar URL")?;
    }
    if !cfg.task_list_url.trim().is_empty() {
        validate_http_url(&cfg.task_list_url, "Task list URL")?;
    }
    for acct in &cfg.extra_accounts {
        if !acct.server_url.trim().is_empty() {
            validate_http_url(&acct.server_url, "CalDAV account server URL")?;
        }
        if !acct.calendar_url.trim().is_empty() {
            validate_http_url(&acct.calendar_url, "CalDAV account calendar URL")?;
        }
        if !acct.task_list_url.trim().is_empty() {
            validate_http_url(&acct.task_list_url, "CalDAV account task list URL")?;
        }
    }
    for raw in &cfg.ics_feed_urls {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        feed_url(trimmed).map_err(|e| format!("Invalid ICS feed URL '{trimmed}': {e}"))?;
    }
    Ok(())
}

/// Validates a Syncthing configuration before saving or polling.
pub fn validate_syncthing_config(cfg: &PersistedSyncthingConfig) -> Result<String, String> {
    let raw = if cfg.api_url.trim().is_empty() {
        syncthing_default_url()
    } else {
        cfg.api_url.trim().to_owned()
    };
    validate_http_url(&raw, "Syncthing API URL")
}
