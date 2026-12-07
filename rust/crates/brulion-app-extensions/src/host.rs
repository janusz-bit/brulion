//! Narrow host traits for `brulion-app-extensions` (R7): clock, picture loading, notebook
//! opening for extension copying, and app/settings integration for [`crate::AppScripting`].
//! No Qt, no async runtime, no global state.

use std::collections::BTreeMap;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use brulion_ai::Image;
use brulion_extensions::{Variant, VariantMap};
use brulion_vault::Vault;
use brulion_vault::config::VaultConfig;
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

/// Wall clock, UTC timestamp, monotonic milliseconds, and local time zone.
pub trait Clock {
    /// Current local wall-clock date and time.
    fn now(&self) -> DateTime;

    /// Current Unix timestamp in milliseconds.
    fn utc_ms(&self) -> i64;

    /// Monotonically increasing elapsed milliseconds (for macro budgets and rate limits).
    fn monotonic_ms(&self) -> i64;

    /// Local time zone (used for scheduled timer notifications).
    fn time_zone(&self) -> TimeZone {
        TimeZone::system()
    }
}

/// Default [`Clock`] backed by the system clock and a monotonic origin.
#[derive(Debug)]
pub struct SystemClock {
    origin: Instant,
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Clock for SystemClock {
    fn now(&self) -> DateTime {
        let ts = Timestamp::now();
        ts.to_zoned_datetime(TimeZone::system()).datetime()
    }

    fn utc_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }

    fn monotonic_ms(&self) -> i64 {
        self.origin.elapsed().as_millis() as i64
    }
}

/// Resolution state of one remote image shown inside [`crate::ExtensionViewModel`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebPictureState {
    /// `"ask"` | `"loading"` | `"ready"` | `"failed"`.
    pub state: String,
    /// Local cached URL when `state == "ready"`, empty otherwise.
    pub url: String,
    /// Error message when `state == "failed"`.
    pub error: String,
}

impl WebPictureState {
    pub fn ask() -> Self {
        Self {
            state: "ask".into(),
            url: String::new(),
            error: String::new(),
        }
    }

    pub fn loading() -> Self {
        Self {
            state: "loading".into(),
            url: String::new(),
            error: String::new(),
        }
    }

    pub fn ready(url: impl Into<String>) -> Self {
        Self {
            state: "ready".into(),
            url: url.into(),
            error: String::new(),
        }
    }

    pub fn failed(error: impl Into<String>) -> Self {
        Self {
            state: "failed".into(),
            url: String::new(),
            error: error.into(),
        }
    }
}

/// Host picture resolution for [`crate::ExtensionViewModel`].
pub trait PictureHost {
    /// Current state of remote image `url` (`ask`, `loading`, `ready`, `failed`).
    fn web_picture(&self, url: &str) -> WebPictureState;

    /// Request asynchronous download/caching of a remote image `url`.
    fn load_web_picture(&self, url: &str);

    /// URL for a vault-local picture `path` (e.g. `"assets/photo.jpg"`), or empty if missing.
    fn asset_url(&self, path: &str) -> String;
}

/// Picture loader for `brulion.ai` image attachments.
pub trait AiPictureLoader {
    /// Load and encode a vault picture named `name` (as written in notes) for an AI request.
    fn load_picture(&self, name: &str) -> Result<Image, String>;
}

/// Opens a target notebook [`Vault`] by root folder path for `copy_to_notebook`.
pub trait NotebookOpener {
    fn open_notebook(&self, root: &str) -> Result<Vault, String>;
}

/// Information about one palette command known to the host app (`brulion.app.commands()`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppCommandInfo {
    pub id: String,
    pub label: String,
    pub category: String,
    pub shortcut: String,
}

/// Host interface consumed by [`crate::AppScripting`] for device settings, notebook config,
/// navigation, commands, toasts, theme overrides, and shared content.
pub trait ScriptingHost {
    /// Read a device setting by its `AppScripting` key (e.g. `"theme"`, `"uiFontSize"`).
    fn device_setting(&self, key: &str) -> Variant;

    /// Write a device setting by its `AppScripting` key; returns `Ok(())` or an error reason.
    fn set_device_setting(&mut self, key: &str, value: &Variant) -> Result<(), String>;

    /// Whether a notebook is currently open.
    fn is_notebook_open(&self) -> bool;

    /// Current notebook's [`VaultConfig`], if open.
    fn vault_config(&self) -> Option<VaultConfig>;

    /// Save an updated [`VaultConfig`] to the open notebook.
    fn save_vault_config(&mut self, config: &VaultConfig) -> Result<(), String>;

    /// Whether `path` (normalized vault path) is a valid theme page in the open notebook.
    fn is_theme_page(&self, path: &str) -> bool;

    /// Current UI dark mode flag (`true` = dark, `false` = light).
    fn dark_mode(&self) -> bool;

    /// Current UI language (`"pl"`, `"en"`, `"de"`, ...).
    fn language(&self) -> String;

    /// Current notebook title (empty if no notebook is open).
    fn notebook_name(&self) -> String;

    /// Current notebook path (empty if no notebook is open).
    fn notebook_path(&self) -> String;

    /// Current navigation route map (`{view, page?, date?, ...}`).
    fn current_route(&self) -> VariantMap;

    /// Whether the app is currently displaying a compact (phone) layout.
    fn is_compact(&self) -> bool {
        false
    }

    /// Known palette commands (`brulion.app.commands()`).
    fn commands(&self) -> Vec<AppCommandInfo>;

    /// Check whether a command id exists.
    fn has_command(&self, id: &str) -> bool {
        self.commands().iter().any(|c| c.id == id)
    }

    /// Apply merged theme token overrides (`{token: value}`) to the UI.
    fn set_theme_overrides(&mut self, overrides: &VariantMap);

    /// Shared content currently handed to the app (e.g. Android share sheet), if any.
    fn shared_content(&self) -> Option<VariantMap> {
        None
    }

    /// Extra platform metadata fields for `brulion.app.state()` (optional).
    fn extra_state(&self) -> BTreeMap<String, Variant> {
        BTreeMap::new()
    }
}
