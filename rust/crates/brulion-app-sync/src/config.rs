//! Settings structs and pure configuration helpers for Nextcloud, device folders, and Syncthing
//! (`workspacesync.h`, `workspacesync.cpp`).

use brulion_qt::{HostAddress, percent_decoded};
use brulion_qurl::{ParsingMode, Url, from_percent_encoding};
use brulion_qxml::{ReadElementText, Reader, TokenType};
use brulion_sync::{nextcloud_dav_url, trim_trailing_slashes};
use brulion_util::unicode::to_lower;

use crate::host::{PlatformKind, SyncPlatform};

/// Maximum size of Syncthing's `config.xml` accepted during discovery (4 MiB).
const MAX_SYNCTHING_CONFIG_BYTES: u64 = 4 * 1024 * 1024;

/// Nextcloud account and schedule settings (from `AppSettings`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextcloudSettings {
    pub enabled: bool,
    pub url: String,
    pub user: String,
    pub password: String,
    /// Relative to the user's files; empty = `"Brulion"`.
    pub folder: String,
    /// Periodic sync interval in minutes (`0` = after edits and about once a day only).
    pub interval_minutes: i32,
    /// Path of another notebook on this device syncing with the same server folder (or a parent /
    /// subfolder). When non-empty, nothing syncs until one notebook gets a different folder.
    pub shared_with: String,
    /// Server folder is end-to-end encrypted (`docs/SYNC-ENCRYPTION.md`).
    pub encrypted: bool,
    /// 32-byte notebook key (empty when this device has not unlocked the folder yet).
    pub notebook_key: Vec<u8>,
}

impl Default for NextcloudSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            url: String::new(),
            user: String::new(),
            password: String::new(),
            folder: String::new(),
            interval_minutes: 15,
            shared_with: String::new(),
            encrypted: false,
            notebook_key: Vec::new(),
        }
    }
}

impl NextcloudSettings {
    /// Enabled, with a server address, a user name, and an app password.
    pub fn is_complete(&self) -> bool {
        self.enabled
            && !self.url.trim().is_empty()
            && !self.user.trim().is_empty()
            && !self.password.is_empty()
    }
}

/// A folder on this device the notebook syncs with (from `AppSettings`'s `DeviceFolderLink`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceFolderSettings {
    /// Android SAF tree URI or local folder path (`""` = none).
    pub address: String,
    /// Human-readable folder name for status/error texts.
    pub name: String,
}

impl DeviceFolderSettings {
    pub fn is_complete(&self) -> bool {
        !self.address.is_empty()
    }
}

/// Syncthing REST access settings (`sync/syncthingApiKey` / `sync/syncthingUrl`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncthingSettings {
    /// Empty: discovered from Syncthing's `config.xml` on desktop (used only with its address or a
    /// loopback URL).
    pub api_key: String,
    /// Empty: the discovered address, else `http://127.0.0.1:8384`.
    pub url: String,
}

/// The server folder a notebook syncs with: `folder` trimmed, or `"Brulion"` when empty.
pub fn default_folder(folder: &str) -> String {
    let f = folder.trim();
    if f.is_empty() {
        "Brulion".to_owned()
    } else {
        f.to_owned()
    }
}

/// Normalises a Nextcloud server URL for account equality checks (`sameNextcloudAccount`).
fn normalized_server(address: &str) -> (String, String, i32, String) {
    let trimmed = address.trim();
    let mut u = Url::parse(trimmed, ParsingMode::Tolerant);
    if u.scheme().is_empty() && !trimmed.is_empty() {
        u = Url::parse(&format!("https://{trimmed}"), ParsingMode::Tolerant);
    }
    let scheme = to_lower(u.scheme());
    let host = to_lower(&u.host());
    let port = if u.port() >= 0 {
        u.port()
    } else if scheme == "http" {
        80
    } else {
        443
    };
    let path = from_percent_encoding(&u.normalized_path_fully_encoded());
    let path = trim_trailing_slashes(&path).to_owned();
    (scheme, host, port, path)
}

/// Whether both `(url, user)` pairs describe the same Nextcloud account (same user on the same
/// server: scheme, host, port and normalised path compared; `"https://"` assumed without a scheme).
///
/// A stored app password is only ever sent to the account it was saved for.
pub fn same_nextcloud_account(url: &str, user: &str, other_url: &str, other_user: &str) -> bool {
    if user.trim() != other_user.trim() {
        return false;
    }
    !url.trim().is_empty() && normalized_server(url) == normalized_server(other_url)
}

/// What a notebook's sync bookkeeping (`LocalStore`'s `"sync/meta"` `"remote"`, `WebDavClient`'s
/// identity) records after syncing with this account and server folder:
/// `"<user>@<WebDAV address of the folder>"`; `""` without a server or user.
pub fn nextcloud_remote(url: &str, user: &str, folder: &str) -> String {
    let url = url.trim();
    let user = user.trim();
    if url.is_empty() || user.is_empty() {
        return String::new();
    }
    let dav = nextcloud_dav_url(url, user, &default_folder(folder));
    format!("{user}@{}", trim_trailing_slashes(&dav))
}

/// The server folder `remote` names on this account (`""` when it names another account).
pub fn nextcloud_remote_folder(url: &str, user: &str, remote: &str) -> String {
    let url = url.trim();
    let user = user.trim();
    if url.is_empty() || user.is_empty() || remote.is_empty() {
        return String::new();
    }
    let dav = nextcloud_dav_url(url, user, "");
    let base = trim_trailing_slashes(&dav);
    let prefix = format!("{user}@{base}/");
    if !remote.starts_with(&prefix) || remote.len() == prefix.len() {
        return String::new();
    }
    percent_decoded(&remote[prefix.len()..])
}

/// Whether `url` (a Syncthing GUI address) names this machine: `localhost`, `127.0.0.0/8` or `::1`.
pub fn is_loopback_url(url: &str) -> bool {
    let host = Url::parse(url.trim(), ParsingMode::Tolerant).host();
    host == "localhost" || HostAddress::parse(&host).is_loopback()
}

fn text16(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// Parses Syncthing's `config.xml` for its `<gui>` address and `<apikey>`.
///
/// Returns `None` when there is no `<apikey>` inside `<gui>`. `"0.0.0.0:8384"` / `"[::]:8384"` /
/// `":8384"` map to loopback; `tls="true"` produces `https://`; Unix socket paths leave `url`
/// empty so the default loopback URL is tried.
pub fn parse_syncthing_config(xml: &[u8]) -> Option<SyncthingSettings> {
    let mut reader = Reader::from_bytes(xml);
    let mut out = SyncthingSettings::default();
    let mut address = String::new();
    let mut tls = false;
    let mut in_gui = false;

    while !reader.at_end() {
        let token = reader.read_next();
        match token {
            TokenType::StartElement => {
                let name = text16(reader.name());
                if name == "gui" && !in_gui {
                    in_gui = true;
                    tls = reader.attributes().iter().any(|attr| {
                        text16(&attr.qualified_name) == "tls" && text16(&attr.value) == "true"
                    });
                } else if in_gui && name == "address" {
                    address = text16(
                        &reader.read_element_text(ReadElementText::ErrorOnUnexpectedElement),
                    )
                    .trim()
                    .to_owned();
                } else if in_gui && name == "apikey" {
                    out.api_key = text16(
                        &reader.read_element_text(ReadElementText::ErrorOnUnexpectedElement),
                    )
                    .trim()
                    .to_owned();
                }
            }
            TokenType::EndElement => {
                if text16(reader.name()) == "gui" {
                    break;
                }
            }
            _ => {}
        }
    }

    if out.api_key.is_empty() {
        return None;
    }
    if !address.is_empty() && !address.starts_with('/') && !address.starts_with("unix") {
        // A GUI listening on every interface is reached through this machine's loopback.
        if let Some(rest) = address.strip_prefix("0.0.0.0:") {
            address = format!("127.0.0.1:{rest}");
        } else if let Some(rest) = address.strip_prefix("[::]:") {
            address = format!("[::1]:{rest}");
        } else if address.starts_with(':') {
            address = format!("127.0.0.1{address}");
        }
        if !address.contains("://") {
            address = format!("{}{address}", if tls { "https://" } else { "http://" });
        }
        out.url = address;
    }
    Some(out)
}

/// Discovers Syncthing's `config.xml` via `platform` (`$XDG_STATE_HOME` or `~/.local/state`, then
/// `$XDG_CONFIG_HOME` or `~/.config`); returns `None` on Android/WASM or when absent.
pub fn discover_syncthing_config(platform: &dyn SyncPlatform) -> Option<SyncthingSettings> {
    if matches!(platform.kind(), PlatformKind::Android | PlatformKind::Wasm) {
        return None;
    }
    let home = platform.home_dir();
    let xdg_file = |variable: &str, home_default: &str| {
        let dir = platform.env_var(variable).unwrap_or_default();
        let base = if dir.is_empty() {
            format!("{home}{home_default}")
        } else {
            dir
        };
        format!("{base}/syncthing/config.xml")
    };
    let files = [
        xdg_file("XDG_STATE_HOME", "/.local/state"),
        xdg_file("XDG_CONFIG_HOME", "/.config"),
    ];
    for file in &files {
        if let Some(bytes) = platform.read_host_file(file, MAX_SYNCTHING_CONFIG_BYTES)
            && bytes.len() as u64 <= MAX_SYNCTHING_CONFIG_BYTES
            && let Some(found) = parse_syncthing_config(&bytes)
        {
            return Some(found);
        }
    }
    None
}
