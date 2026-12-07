//! Pure Nextcloud remote identity helpers (`src/app/shell/workspacesync.h`, `workspacesync.cpp`).

use brulion_qurl::{Url, from_percent_encoding};
use brulion_sync::url::{nextcloud_dav_url, trim_trailing_slashes};

/// The server folder a notebook syncs with: `folder` trimmed, or `"Brulion"` when empty.
pub fn default_folder(folder: &str) -> &str {
    let f = folder.trim();
    if f.is_empty() { "Brulion" } else { f }
}

/// Whether both `(url, user)` pairs name the same Nextcloud account (same user and normalized
/// server scheme, host, port, and path).
pub fn same_nextcloud_account(url: &str, user: &str, other_url: &str, other_user: &str) -> bool {
    if user.trim() != other_user.trim() {
        return false;
    }
    let server = |address: &str| {
        let trimmed = address.trim();
        let mut u = Url::new(trimmed);
        if u.scheme().is_empty() && !trimmed.is_empty() {
            u = Url::new(&format!("https://{trimmed}"));
        }
        let scheme = brulion_util::unicode::to_lower(u.scheme());
        let host = brulion_util::unicode::to_lower(&u.host());
        let port = match u.port() {
            p if p >= 0 => p,
            _ if scheme == "http" => 80,
            _ => 443,
        };
        let path = trim_trailing_slashes(&brulion_qt::clean_path(&u.path_decoded())).to_owned();
        (scheme, host, port, path)
    };
    !url.trim().is_empty() && server(url) == server(other_url)
}

/// What a notebook's sync bookkeeping records for `(url, user, folder)`
/// (`WebDavClient::identity()`): `"<user>@<dav-url>"`, or `""` when server or user is missing.
pub fn nextcloud_remote(url: &str, user: &str, folder: &str) -> String {
    let url = url.trim();
    let user = user.trim();
    if url.is_empty() || user.is_empty() {
        return String::new();
    }
    let dav = nextcloud_dav_url(url, user, default_folder(folder));
    format!("{user}@{}", trim_trailing_slashes(&dav))
}

/// Server folder named by `remote` when it belongs to `(url, user)`, or `""` otherwise.
pub fn nextcloud_remote_folder(url: &str, user: &str, remote: &str) -> String {
    let url = url.trim();
    let user = user.trim();
    if url.is_empty() || user.is_empty() || remote.is_empty() {
        return String::new();
    }
    let base = nextcloud_dav_url(url, user, "");
    let prefix = format!("{user}@{}/", trim_trailing_slashes(&base));
    let Some(rest) = remote.strip_prefix(&prefix) else {
        return String::new();
    };
    if rest.is_empty() {
        return String::new();
    }
    from_percent_encoding(rest)
}
