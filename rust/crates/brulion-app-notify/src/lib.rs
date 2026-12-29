//! Platform notification adapters' logic without Qt and without OS I/O (`src/app/notify`,
//! docs/RUST.md Phase 7).
//!
//! No Qt, no async runtime, no OS I/O, and no system clock (R7): D-Bus, WinRT toasts, Android's
//! Kotlin bridge, browser notifications, settings storage, timers, and the wall clock come through
//! narrow host traits; Qt signals become events drained via `take_events()`. Reminders stay in
//! local wall-clock time (`jiff::ZonedDateTime`), never converted through UTC.
//!
//! | Module (C++ file) | API |
//! |---|---|
//! | [`soundchoice`] (`soundchoice.{h,cpp}`) | [`SoundKind`], [`SoundMode`], [`SoundChoice`], [`HintValue`], [`Hints`], key/JSON helpers, [`is_sound_file`], [`sound_file_path`], [`desktop_theme_sounds`], [`apply_desktop_sound_hints`] |
//! | [`notifier`] (`notifier.{h,cpp}`) | [`MESSAGE_ID_PREFIX`], [`is_message`], [`SoundText`], [`sound_text`], [`NotifierEvent`], [`NotifierState`], [`Notifier`] |
//! | [`desktop`] (`desktopnotifier.{h,cpp}`) | [`DesktopNotification`], [`build_desktop_notification`], [`build_sound_preview`], [`NotificationBus`], [`NotifyOutcome`], [`BusEvent`], [`DesktopNotifier`] |
//! | [`toastxml`] (`toastxml.{h,cpp}`) | [`ToastSetting`], [`ToastActivation`], [`toasts_allowed`], [`windows_toast_sounds`], [`windows_toast_sound_for`], [`toast_arguments`], [`parse_toast_arguments`], [`toast_loops_its_sound`], [`build_toast_xml`] |
//! | [`androidpayload`] (`androidpayload.{h,cpp}`) | [`android_reminder_item`], [`android_timer_item`], [`android_message_item`], [`android_reminder_payload`], [`AndroidDoneRequest`], [`android_done_requests`], [`android_sound_item`], [`android_sound_settings`], [`android_sound_preview`], [`android_picked_sound`] |
//! | [`remindersounds`] (`remindersounds.{h,cpp}`) | [`SoundStorage`], [`ReminderSoundsEvent`], [`ReminderSounds`] |
//! | [`android`] (`androidnotifier.{h,cpp}`) | [`AndroidScheduleResult`], [`AndroidBridge`], [`AndroidNotifier`] |
//! | [`dbus`] (`dbusnotificationbus.{h,cpp}`) | [`DBusTransport`], [`DBusNotificationBus`] |
//! | [`wintoast`] (`windowstoastbus.{h,cpp}`) | [`WinToastHost`], [`WindowsToastBus`], [`WIN_TOAST_GROUP`] |
//! | [`web`] (`wasmnotifiersink.{h,cpp}`) | [`WebPermission`], [`WebNotificationHost`], [`WebNotifierSink`] |
//! | [`testing`] (test doubles) | [`testing::FakeBus`], [`testing::FakeNotifier`], [`testing::MemorySoundStorage`], [`testing::FakeAndroidBridge`], [`testing::FakeDBusTransport`], [`testing::FakeWinToastHost`], [`testing::FakeWebHost`], [`testing::FakeClock`] |
//!
//! # Differences from the C++
//!
//! * Signals are events drained with `take_events()`; timers are state the host drives
//!   (`DesktopNotifier::ring_timer_active` / `fire_ring_timer`).
//! * Wayland activation tokens are emitted as [`NotifierEvent::ActivationToken`] instead of
//!   calling `qputenv("XDG_ACTIVATION_TOKEN", …)` (`#![forbid(unsafe_code)]`, R11).
//! * `DesktopNotification::hints` uses typed [`HintValue`] (`Byte`/`Bool`/`String`) instead of
//!   `QVariantMap`; `SoundChoice` serialises to [`brulion_qtjson::Object`].
//! * `ScheduledNotification::at` is `jiff::ZonedDateTime` (always valid; C++'s invalid `QDateTime`
//!   has no counterpart, and `QDate()` is `Option<jiff::civil::Date>`).
//! * Rust `&str` cannot hold lone UTF-16 surrogates (R5); XML 1.0 control characters and
//!   `U+FFFE`/`U+FFFF` are stripped by [`build_toast_xml`] as in C++.
//! * `"Snooze %n min"` replaces `%n` directly (no catalog plural selection yet, matching
//!   `brulion-app-code` and `brulion-cloudimport`).
//! * `ReminderSounds` has no process-wide static `instance()` singleton; the host owns it.
//! * `is_sound_file` recognises both Unix `/` and Windows drive/UNC absolute paths on every OS.

#![forbid(unsafe_code)]

pub mod android;
pub mod androidpayload;
pub mod dbus;
pub mod desktop;
pub mod notifier;
pub mod remindersounds;
pub mod soundchoice;
pub mod testing;
pub mod toastxml;
pub mod web;
pub mod wintoast;

pub use android::{AndroidBridge, AndroidNotifier, AndroidScheduleResult};
pub use androidpayload::{
    AndroidDoneRequest, android_done_requests, android_message_item, android_picked_sound,
    android_reminder_item, android_reminder_payload, android_sound_item, android_sound_preview,
    android_sound_settings, android_timer_item,
};
pub use dbus::{DBusNotificationBus, DBusTransport};
pub use desktop::{
    BusEvent, DEFAULT_RING_INTERVAL_MS, DESKTOP_APP_ID, DesktopNotification, DesktopNotifier,
    DesktopRedactor, NotificationBus, NotifyOutcome, build_desktop_notification,
    build_redacted_desktop_notification, build_sound_preview, desktop_app_id,
};
pub use notifier::{
    DEFAULT_SNOOZE_MINUTES, MAX_SNOOZE_MINUTES, MESSAGE_ID_PREFIX, MIN_SNOOZE_MINUTES, Notifier,
    NotifierEvent, NotifierState, SoundText, TIMER_ID_PREFIX, is_message, is_timer, sound_text,
};
pub use remindersounds::{ReminderSounds, ReminderSoundsEvent, SoundStorage};
pub use soundchoice::{
    DESKTOP_THEME_SOUNDS, HintValue, Hints, SoundChoice, SoundKind, SoundMode,
    apply_desktop_sound_hints, default_alarm_theme_sound, desktop_theme_sounds, is_sound_file,
    normalized_sound, sound_file_name, sound_file_path, sound_from_json, sound_kind_from_key,
    sound_kind_key, sound_mode_from_key, sound_mode_key, sound_to_json,
};
pub use toastxml::{
    ToastActivation, ToastSetting, build_toast_xml, parse_toast_arguments, toast_arguments,
    toast_loops_its_sound, toasts_allowed, windows_toast_sound_for, windows_toast_sounds,
};
pub use web::{WebNotificationHost, WebNotifierSink, WebPermission};
pub use wintoast::{WIN_TOAST_GROUP, WinToastHost, WindowsToastBus};
