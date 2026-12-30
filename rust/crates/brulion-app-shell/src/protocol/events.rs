//! Reactive `ShellEvent` notifications and change/toast enums.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[cfg(doc)]
use super::CanvasSaveParams;
use super::settings::{default_dark_surface, default_interface_scale, default_light_surface};
use super::{
    AccentName, AgentThreadState, AppSettingsSnapshot, NavigateTarget, OutlineStyle, SyncStatus,
    ThemeMode, UiDensity, UpcomingReminder,
};

// ---- Reactive Shell Events ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum VaultChangeReason {
    Opened,
    /// Made in a folder that was not there, or was empty.
    Created,
    Closed,
    /// Its files are gone: what a window keeps for it goes, too.
    Deleted,
    /// Taken off the list alone: its files stay, and so does what a window keeps for it.
    Removed,
    Pages,
    Tasks,
    Journal,
    /// A board was saved by the view that shows it ([`CanvasSaveParams::from_view`]).
    Canvas,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ToastTone {
    Neutral,
    Success,
    Warning,
    Danger,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type")]
pub enum ShellEvent {
    #[serde(rename = "vault.changed", rename_all = "camelCase")]
    VaultChanged {
        vault_path: String,
        reason: VaultChangeReason,
    },
    #[serde(rename = "theme.changed", rename_all = "camelCase")]
    ThemeChanged {
        css_vars: BTreeMap<String, String>,
        dark: bool,
        new_look: bool,
        accent: AccentName,
        outline_style: OutlineStyle,
        reduce_motion: bool,
        #[serde(default)]
        theme_mode: ThemeMode,
        #[serde(default)]
        custom_accent: String,
        #[serde(default = "default_light_surface")]
        light_surface: String,
        #[serde(default = "default_dark_surface")]
        dark_surface: String,
        #[serde(default = "default_interface_scale")]
        interface_scale: i32,
        #[serde(default)]
        density: UiDensity,
        #[serde(default)]
        ui_font: String,
        #[serde(default)]
        reading_font: String,
        #[serde(default)]
        mono_font: String,
    },
    #[serde(rename = "settings.changed", rename_all = "camelCase")]
    SettingsChanged { settings: Box<AppSettingsSnapshot> },
    #[serde(rename = "extensions.changed", rename_all = "camelCase")]
    ExtensionsChanged { revision: u64 },
    /// Encrypted notes were locked: by the user (`page_id`: this one alone), with the app or the
    /// notebook, or as they were not used for the time set (`time_over`). A window shows none of
    /// their text. After the time was over, what was typed is taken for a few seconds more, and
    /// the window keeps what cannot be saved until the note is unlocked; a lock by hand drops it.
    /// `by_hand`: the user locked these notes themselves, not the app or the notebook.
    #[serde(rename = "encryption.locked", rename_all = "camelCase")]
    EncryptionLocked {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page_id: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        time_over: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        by_hand: bool,
    },
    /// The encrypted note `page_id` was decrypted for good, with its password, and is gone: what a
    /// window hid until its unlock is there again.
    #[serde(rename = "encryption.decrypted", rename_all = "camelCase")]
    EncryptionDecrypted { page_id: String },
    /// The app was locked or unlocked, in whichever window: each shows the lock, or opens with it.
    #[serde(rename = "lock.changed", rename_all = "camelCase")]
    LockChanged { locked: bool },
    #[serde(rename = "sync.status", rename_all = "camelCase")]
    SyncStatus { status: SyncStatus },
    #[serde(rename = "reminder.upcoming", rename_all = "camelCase")]
    ReminderUpcoming { reminder: UpcomingReminder },
    #[serde(rename = "agent.status", rename_all = "camelCase")]
    AgentStatus {
        thread_id: String,
        state: AgentThreadState,
        waiting_count: usize,
        running_count: usize,
    },
    #[serde(rename = "navigate", rename_all = "camelCase")]
    Navigate { target: NavigateTarget },
    #[serde(rename = "toast", rename_all = "camelCase")]
    Toast {
        id: String,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<ToastTone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_command_id: Option<String>,
    },
}
