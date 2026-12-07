//! Background check target configuration and scheduling constants (`backgroundcheck.h`,
//! `backgroundentry.h`).
//!
//! `Target` is the JSON contract stored by the platform side (Android Kotlin `BackgroundCheck.kt`,
//! Tauri v2, or a desktop background job) describing which notebook to check, how its reminders
//! are formatted, how often to check, and whether to sync with Nextcloud or a linked device folder
//! first. Passwords never travel in `Target`.

use brulion_dates::ui_language;
use brulion_qtjson::{Object, Value};
use brulion_reminders::DEFAULT_RING_MINUTES;

/// Allowed check intervals (minutes): off, every 15 minutes (the shortest period Android
/// `JobScheduler` allows), every 30 minutes (the default), every hour.
pub const INTERVAL_CHOICES: [i32; 4] = [0, 15, 30, 60];

/// Default background check interval in minutes.
pub const DEFAULT_INTERVAL_MINUTES: i32 = 30;

/// Setting key in device-local app settings (`AppSettings::value()`).
pub const INTERVAL_SETTING_KEY: &str = "reminders/backgroundCheckMinutes";

/// Process argument used by Android's `BackgroundCheckService` (`android/AndroidManifest.xml`).
pub const BACKGROUND_CHECK_ARGUMENT: &str = "--background-check";

/// Process argument used by Android's `AutomationService` (`android/AndroidManifest.xml`).
pub const AUTOMATION_ARGUMENT: &str = "--automation";

/// Default timeout for a single sync phase (Nextcloud, device folder, or CalDAV) in milliseconds.
pub const DEFAULT_SYNC_TIMEOUT_MS: i32 = 3 * 60 * 1000;

/// Default whole-check timeout used by the headless check service in milliseconds.
pub const DEFAULT_CHECK_TIMEOUT_MS: i32 = 4 * 60 * 1000;

/// Queue polling cadence used by the headless automation service in milliseconds.
pub const AUTOMATION_POLL_MS: i32 = 50;

/// Maximum log file size for headless background processes (`LoggerOptions::maxFileBytes`).
pub const LOG_MAX_FILE_BYTES: usize = 256 * 1024;

/// Nearest choice in [`INTERVAL_CHOICES`] (negative or zero: off; ties go to the longer period).
pub fn normalized_interval(minutes: i32) -> i32 {
    if minutes <= 0 {
        return 0;
    }
    let mut best = INTERVAL_CHOICES[1];
    let target = i64::from(minutes);
    for choice in INTERVAL_CHOICES {
        if choice > 0 && i64::from(choice).abs_diff(target) <= i64::from(best).abs_diff(target) {
            best = choice;
        }
    }
    best
}

/// Nextcloud WebDAV sync parameters stored in [`Target`].
///
/// The app password is never part of this structure; the headless process reads it from the app's
/// private secrets folder (`secrets/nextcloud-password`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NextcloudTarget {
    /// WebDAV address of the notebook's server folder.
    pub dav_url: String,
    pub user: String,
    /// This device's name in conflict copies.
    pub device: String,
}

/// Linked device-folder sync parameters stored in [`Target`] (e.g. a Syncthing folder picked via
/// Android SAF). Takes precedence over [`Target::nextcloud`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FolderTarget {
    /// Device folder address (Android: picked folder's tree URI; desktop/tests: folder path).
    pub address: String,
    /// This device's name in conflict copies.
    pub device: String,
}

/// Notebook and options that a background check operates on (`brulion::background::Target`).
///
/// JSON schema:
/// ```json
/// {
///   "root": "...",
///   "stateDir": "...",
///   "vault": "...",
///   "ringMinutes": 10,
///   "language": "pl",
///   "intervalMinutes": 30,
///   "followOutsideLinks": false,
///   "hideText": false,
///   "nextcloud": { "davUrl": "...", "user": "...", "device": "..." },
///   "folder": { "address": "...", "device": "..." }
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Absolute notebook folder path.
    pub root: String,
    /// Device state folder (`LocalStore`, index cache, `History`, `calendars/`).
    pub state_dir: String,
    /// `Vault::id()` of the notebook, stamped onto every reminder.
    pub vault: String,
    /// Alarm ring duration in minutes (1–60).
    pub ring_minutes: i32,
    /// UI language code (`"pl"`, `"en"`, `"de"`).
    pub language: String,
    /// Periodic check interval in minutes (`0` means disabled).
    pub interval_minutes: i32,
    /// Follow folder symlinks outside the notebook (`AppSettings::followsOutsideLinks`).
    /// When absent in JSON (a target saved by an older app version), defaults to `true` so sync
    /// does not treat linked files as deleted before the app opens and settles the setting.
    pub follow_outside_links: bool,
    /// Hide note text in notifications (app lock privacy setting: `without_note_text`).
    pub hide_text: bool,
    /// Optional Nextcloud WebDAV sync configuration.
    pub nextcloud: Option<NextcloudTarget>,
    /// Optional linked device folder sync configuration (takes precedence over `nextcloud`).
    pub folder: Option<FolderTarget>,
}

impl Default for Target {
    fn default() -> Self {
        Self {
            root: String::new(),
            state_dir: String::new(),
            vault: String::new(),
            ring_minutes: DEFAULT_RING_MINUTES,
            language: "pl".to_owned(),
            interval_minutes: DEFAULT_INTERVAL_MINUTES,
            follow_outside_links: false,
            hide_text: false,
            nextcloud: None,
            folder: None,
        }
    }
}

impl Target {
    /// True when the target names a notebook and background checks are enabled.
    pub fn is_valid(&self) -> bool {
        !self.root.is_empty()
            && !self.state_dir.is_empty()
            && !self.vault.is_empty()
            && self.interval_minutes > 0
    }

    /// Serialises the target to the JSON object kept by the platform side.
    pub fn to_json(&self) -> Object {
        let mut json = Object::new();
        json.insert("root", self.root.as_str());
        json.insert("stateDir", self.state_dir.as_str());
        json.insert("vault", self.vault.as_str());
        json.insert("ringMinutes", self.ring_minutes);
        json.insert("language", self.language.as_str());
        json.insert("intervalMinutes", self.interval_minutes);
        json.insert("followOutsideLinks", self.follow_outside_links);
        json.insert("hideText", self.hide_text);
        if let Some(nc) = &self.nextcloud {
            let mut obj = Object::new();
            obj.insert("davUrl", nc.dav_url.as_str());
            obj.insert("user", nc.user.as_str());
            obj.insert("device", nc.device.as_str());
            json.insert("nextcloud", Value::Object(obj));
        }
        if let Some(folder) = &self.folder {
            let mut obj = Object::new();
            obj.insert("address", folder.address.as_str());
            obj.insert("device", folder.device.as_str());
            json.insert("folder", Value::Object(obj));
        }
        json
    }

    /// Parses and normalises a target from JSON. Returns `None` if `root`, `stateDir`, or
    /// `vault` is missing or empty.
    pub fn from_json(json: &Object) -> Option<Self> {
        let root = json.value("root").to_qstring();
        let state_dir = json.value("stateDir").to_qstring();
        let vault = json.value("vault").to_qstring();
        if root.is_empty() || state_dir.is_empty() || vault.is_empty() {
            return None;
        }
        let ring_minutes = json
            .value("ringMinutes")
            .to_int_or(DEFAULT_RING_MINUTES)
            .clamp(1, 60);
        let language = ui_language(&json.value("language").to_qstring()).to_owned();
        let interval_minutes = normalized_interval(
            json.value("intervalMinutes")
                .to_int_or(DEFAULT_INTERVAL_MINUTES),
        );
        // Absent key: target saved by an older version before the setting existed.
        let follow_outside_links = json.value("followOutsideLinks").to_bool_or(true);
        let hide_text = json.value("hideText").to_bool_or(false);

        let nextcloud = json.value("nextcloud").as_object().and_then(|nc| {
            let dav_url = nc.value("davUrl").to_qstring();
            let user = nc.value("user").to_qstring();
            if dav_url.is_empty() || user.is_empty() {
                return None;
            }
            Some(NextcloudTarget {
                dav_url,
                user,
                device: nc.value("device").to_qstring(),
            })
        });

        let folder = json.value("folder").as_object().and_then(|f| {
            let address = f.value("address").to_qstring();
            if address.is_empty() {
                return None;
            }
            Some(FolderTarget {
                address,
                device: f.value("device").to_qstring(),
            })
        });

        Some(Self {
            root,
            state_dir,
            vault,
            ring_minutes,
            language,
            interval_minutes,
            follow_outside_links,
            hide_text,
            nextcloud,
            folder,
        })
    }
}
