//! The sound of `⏰` reminders and `⏰!` alarms (`soundchoice.h` / `soundchoice.cpp`): a
//! device-local setting applied by each platform's notifier.
//!
//! * [`SoundMode::Default`] — the system's sound: Android uses the channel's default (notification
//!   sound for reminders, alarm sound for alarms); Linux sets no sound hint for reminders and
//!   `"alarm-clock-elapsed"` for alarms; the browser uses its own.
//! * [`SoundMode::Custom`] — `uri`: Android a ringtone URI (`content://…`); Linux a freedesktop
//!   sound-theme name (`"bell"`, hint `"sound-name"`) or a sound file (`file:///…/x.oga`, hint
//!   `"sound-file"`); Windows a `ms-winsoundevent:Notification.<name>` name.
//! * [`SoundMode::VibrateOnly`] — Android vibration only (desktops treat it like
//!   [`SoundMode::Silent`]).
//! * [`SoundMode::Silent`] — no sound and no vibration (`"suppress-sound"` on Linux).
//!
//! A custom `uri`/`title` is kept while another mode is selected, so switching back to
//! [`SoundMode::Custom`] restores the chosen ringtone.

use std::collections::BTreeMap;

use brulion_qtjson::Object;

/// Which sound setting: `⏰` reminders or `⏰!` alarms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SoundKind {
    Reminder,
    Alarm,
}

/// How a reminder or alarm sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SoundMode {
    #[default]
    Default,
    Custom,
    VibrateOnly,
    Silent,
}

/// One sound setting (`SoundChoice`): mode, remembered custom URI, and shown title.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SoundChoice {
    pub mode: SoundMode,
    /// The custom sound; kept while another mode is selected.
    pub uri: String,
    /// Shown name of the custom sound (ringtone title, file name); `""` = derived by the UI.
    pub title: String,
}

impl SoundChoice {
    /// Builds a [`SoundChoice`] from its fields (not normalised; call [`normalized_sound`] when
    /// sanitising input).
    pub fn new(mode: SoundMode, uri: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            mode,
            uri: uri.into(),
            title: title.into(),
        }
    }

    /// A custom sound plays (`mode == SoundMode::Custom` with a non-empty `uri`).
    pub fn is_custom(&self) -> bool {
        self.mode == SoundMode::Custom && !self.uri.is_empty()
    }
}

/// A typed value inside [`crate::desktop::DesktopNotification::hints`].
///
/// The freedesktop notification specification requires `"urgency"` to be a D-Bus byte (`u8`),
/// `"resident"`, `"transient"` and `"suppress-sound"` to be booleans, and `"desktop-entry"`,
/// `"sound-name"` and `"sound-file"` to be strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HintValue {
    Byte(u8),
    Bool(bool),
    String(String),
}

impl HintValue {
    pub fn as_byte(&self) -> Option<u8> {
        match *self {
            Self::Byte(b) => Some(b),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match *self {
            Self::Bool(b) => Some(b),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

/// Hint map of a desktop notification, in deterministic key order.
pub type Hints = BTreeMap<String, HintValue>;

/// Freedesktop sound-theme names the settings offer (sound-naming specification).
pub const DESKTOP_THEME_SOUNDS: &[&str] = &[
    "message-new-instant",
    "bell",
    "complete",
    "alarm-clock-elapsed",
    "phone-incoming-call",
];

/// `"reminder"` | `"alarm"`.
pub fn sound_kind_key(kind: SoundKind) -> &'static str {
    match kind {
        SoundKind::Alarm => "alarm",
        SoundKind::Reminder => "reminder",
    }
}

/// Parses `"reminder"` or `"alarm"`; `None` when unknown.
pub fn sound_kind_from_key(key: &str) -> Option<SoundKind> {
    match key {
        "alarm" => Some(SoundKind::Alarm),
        "reminder" => Some(SoundKind::Reminder),
        _ => None,
    }
}

/// `"default"` | `"custom"` | `"vibrate"` | `"silent"` (settings, QML, Android JSON).
pub fn sound_mode_key(mode: SoundMode) -> &'static str {
    match mode {
        SoundMode::Default => "default",
        SoundMode::Custom => "custom",
        SoundMode::VibrateOnly => "vibrate",
        SoundMode::Silent => "silent",
    }
}

/// Parses `"default"`, `"custom"`, `"vibrate"` or `"silent"`; `None` when unknown (callers fall
/// back to [`SoundMode::Default`]).
pub fn sound_mode_from_key(key: &str) -> Option<SoundMode> {
    match key {
        "default" => Some(SoundMode::Default),
        "custom" => Some(SoundMode::Custom),
        "vibrate" => Some(SoundMode::VibrateOnly),
        "silent" => Some(SoundMode::Silent),
        _ => None,
    }
}

/// Trimmed URI, simplified title; [`SoundMode::Custom`] without a URI becomes
/// [`SoundMode::Default`].
pub fn normalized_sound(mut choice: SoundChoice) -> SoundChoice {
    choice.uri = choice.uri.trim().to_owned();
    choice.title = brulion_qt::simplified(&choice.title);
    if choice.mode == SoundMode::Custom && choice.uri.is_empty() {
        choice.mode = SoundMode::Default;
    }
    choice
}

/// Serialises `choice` as `{ "mode", "uri", "title" }`.
pub fn sound_to_json(choice: &SoundChoice) -> Object {
    let mut map = Object::new();
    map.insert("mode", sound_mode_key(choice.mode));
    map.insert("uri", choice.uri.as_str());
    map.insert("title", choice.title.as_str());
    map
}

/// Reads `{ "mode", "uri", "title" }` (normalised; unknown modes become [`SoundMode::Default`]).
pub fn sound_from_json(map: &Object) -> SoundChoice {
    let mode = sound_mode_from_key(&map.value("mode").to_qstring()).unwrap_or_default();
    let uri = map.value("uri").to_qstring();
    let title = map.value("title").to_qstring();
    normalized_sound(SoundChoice { mode, uri, title })
}

/// True for a Unix absolute path (`/…`) or a Windows drive / UNC path (`C:/…`, `C:\…`, `\\…`).
fn is_absolute_path(uri: &str) -> bool {
    if uri.starts_with('/') || uri.starts_with("\\\\") {
        return true;
    }
    let b = uri.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'/' || b[2] == b'\\')
}

/// True when `uri` names a sound file (a `file:` URL or an absolute path), not a theme name.
pub fn is_sound_file(uri: &str) -> bool {
    brulion_qt::starts_with_ignoring_case(uri, "file:") || is_absolute_path(uri)
}

/// The local path of a sound file URI (`""` for theme names or non-file URIs).
pub fn sound_file_path(uri: &str) -> String {
    if brulion_qt::starts_with_ignoring_case(uri, "file:") {
        return brulion_qurl::Url::new(uri).to_local_file();
    }
    if is_absolute_path(uri) {
        return brulion_qt::clean_path(uri);
    }
    String::new()
}

/// The file name component of a sound file URI (matching `QUrl::fromLocalFile(path).fileName()`).
pub fn sound_file_name(uri: &str) -> String {
    let path = sound_file_path(uri);
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// Freedesktop sound-theme names offered in desktop settings.
pub fn desktop_theme_sounds() -> Vec<String> {
    DESKTOP_THEME_SOUNDS.iter().map(|&s| s.to_owned()).collect()
}

/// The theme sound of alarms with the default sound.
pub fn default_alarm_theme_sound() -> &'static str {
    "alarm-clock-elapsed"
}

/// Sets the freedesktop notification's sound hints for `choice` (removing earlier sound hints):
/// `"sound-name"` / `"sound-file"`, or `"suppress-sound"` for [`SoundMode::Silent`] and
/// [`SoundMode::VibrateOnly`]. The default of an alarm is `"alarm-clock-elapsed"`; the default of
/// a reminder sets nothing.
pub fn apply_desktop_sound_hints(hints: &mut Hints, choice: &SoundChoice, kind: SoundKind) {
    hints.remove("sound-name");
    hints.remove("sound-file");
    hints.remove("suppress-sound");
    match choice.mode {
        SoundMode::Silent | SoundMode::VibrateOnly => {
            // Desktops do not vibrate: nothing to hear either.
            hints.insert("suppress-sound".to_owned(), HintValue::Bool(true));
            return;
        }
        SoundMode::Custom if !choice.uri.is_empty() => {
            if is_sound_file(&choice.uri) {
                let path = sound_file_path(&choice.uri);
                if !path.is_empty() {
                    hints.insert("sound-file".to_owned(), HintValue::String(path));
                    return;
                }
            } else {
                hints.insert(
                    "sound-name".to_owned(),
                    HintValue::String(choice.uri.clone()),
                );
                return;
            }
        }
        SoundMode::Default | SoundMode::Custom => {}
    }
    // The default: alarms ring like an alarm clock, reminders sound as the desktop decides.
    if kind == SoundKind::Alarm {
        hints.insert(
            "sound-name".to_owned(),
            HintValue::String(default_alarm_theme_sound().to_owned()),
        );
    }
}
