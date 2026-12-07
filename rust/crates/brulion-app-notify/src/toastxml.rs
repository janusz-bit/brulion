//! Windows toast notification XML and activation arguments (`toastxml.h` / `toastxml.cpp`).
//!
//! Built on every platform so desktop tests cover the full toast schema. [`build_toast_xml`] maps
//! a [`DesktopNotification`] onto Windows toast XML using [`brulion_qxml::Writer`], matching
//! `QXmlStreamWriter` byte for byte.

use brulion_qxml::Writer;

use crate::desktop::DesktopNotification;

const ARGUMENTS_PREFIX: &str = "brulion-toast:";

/// What Windows `ToastNotifier::Setting()` reports for this app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToastSetting {
    /// `Setting()` threw (an unpackaged app gets `ERROR_NOT_FOUND` before its first toast).
    Unknown,
    Enabled,
    DisabledForApplication,
    DisabledForUser,
    DisabledByGroupPolicy,
    DisabledByManifest,
}

/// Parsed activation arguments of a Windows toast (`ToastActivatedEventArgs::Arguments()`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToastActivation {
    pub valid: bool,
    pub id: u32,
    /// `"default"`, `"snooze"`, `"ok"`, or `"done"`.
    pub action: String,
}

/// Filters out characters XML 1.0 cannot represent (control characters, `U+FFFE`, `U+FFFF`).
fn xml_safe(text: &str) -> String {
    text.chars()
        .filter(|&c| {
            let u = u32::from(c);
            u == 0x9
                || u == 0xA
                || u == 0xD
                || (0x20..=0xD7FF).contains(&u)
                || (0xE000..=0xFFFD).contains(&u)
                || u >= 0x10000
        })
        .collect()
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn is_action_key(key: &str) -> bool {
    matches!(key, "default" | "snooze" | "ok" | "done")
}

/// All known actions except `"default"` (which is the toast's `launch` attribute).
fn toast_buttons(notification: &DesktopNotification) -> Vec<(&str, &str)> {
    let mut buttons = Vec::new();
    for pair in notification.actions.as_chunks::<2>().0 {
        let key = pair[0].as_str();
        let label = pair[1].as_str();
        if key != "default" && is_action_key(key) {
            buttons.push((key, label));
        }
    }
    buttons
}

/// Alarms and reminders that wait for the user stay on screen; Windows requires a button for that.
fn toast_scenario(notification: &DesktopNotification, has_buttons: bool) -> &'static str {
    let urgency = notification
        .hints
        .get("urgency")
        .and_then(|v| v.as_byte())
        .unwrap_or(0);
    let resident = notification
        .hints
        .get("resident")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let alarm = urgency >= 2 || resident;
    if has_buttons && alarm {
        return "alarm";
    }
    if has_buttons && notification.expire_timeout == 0 {
        return "reminder";
    }
    ""
}

/// The Windows sound event name for `notification` (`""` for default sound or silence).
fn toast_sound(notification: &DesktopNotification) -> String {
    if notification
        .hints
        .get("suppress-sound")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return String::new();
    }
    let name = notification
        .hints
        .get("sound-name")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    windows_toast_sound_for(name)
}

/// The 25 Windows notification sounds offered in settings (`ms-winsoundevent:Notification.<name>`):
/// `Default`, `IM`, `Mail`, `Reminder`, `SMS`, `Looping.Alarm`, `Looping.Alarm2`…`10`,
/// `Looping.Call`, `Looping.Call2`…`10`.
pub fn windows_toast_sounds() -> Vec<String> {
    let mut sounds: Vec<String> = ["Default", "IM", "Mail", "Reminder", "SMS"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    for looping in ["Looping.Alarm", "Looping.Call"] {
        sounds.push(looping.to_owned());
        for i in 2..=10 {
            sounds.push(format!("{looping}{i}"));
        }
    }
    sounds
}

/// Maps a `"sound-name"` hint to a Windows toast sound event name (`""` when none applies):
/// either one of [`windows_toast_sounds`] verbatim, or a freedesktop name with a Windows
/// counterpart (`alarm-clock-elapsed`, `phone-incoming-call`, `message-new-instant`).
pub fn windows_toast_sound_for(sound_name: &str) -> String {
    if windows_toast_sounds().iter().any(|s| s == sound_name) {
        return sound_name.to_owned();
    }
    match sound_name {
        "alarm-clock-elapsed" => "Looping.Alarm".to_owned(),
        "phone-incoming-call" => "Looping.Call".to_owned(),
        "message-new-instant" => "IM".to_owned(),
        _ => String::new(),
    }
}

/// Builds the activation arguments of a toast click (`"default"`) or button.
pub fn toast_arguments(id: u32, action: &str) -> String {
    format!("{ARGUMENTS_PREFIX}id={id}&action={action}")
}

/// Strictly parses `"brulion-toast:id=<1–4294967295>&action=<default|snooze|ok|done>"`
/// (ASCII decimal digits only, no sign, no whitespace, no extra segments).
pub fn parse_toast_arguments(arguments: &str) -> ToastActivation {
    let Some(rest) = arguments.strip_prefix(ARGUMENTS_PREFIX) else {
        return ToastActivation::default();
    };
    let mut parts = rest.split('&');
    let (Some(first), Some(second), None) = (parts.next(), parts.next(), parts.next()) else {
        return ToastActivation::default();
    };
    let (Some(digits), Some(action)) = (first.strip_prefix("id="), second.strip_prefix("action="))
    else {
        return ToastActivation::default();
    };
    if digits.is_empty() || digits.len() > 10 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return ToastActivation::default();
    }
    let Ok(id) = digits.parse::<u64>() else {
        return ToastActivation::default();
    };
    if id == 0 || id > u64::from(u32::MAX) || !is_action_key(action) {
        return ToastActivation::default();
    }
    ToastActivation {
        valid: true,
        id: id as u32,
        action: action.to_owned(),
    }
}

/// Builds Windows toast XML for `notification` with tag/id `id`.
pub fn build_toast_xml(notification: &DesktopNotification, id: u32) -> String {
    let buttons = toast_buttons(notification);
    let transient = notification
        .hints
        .get("transient")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let suppress_sound = notification
        .hints
        .get("suppress-sound")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let mut w = Writer::new();
    w.write_start_element(&utf16("toast"));
    w.write_attribute(&utf16("launch"), &utf16(&toast_arguments(id, "default")));
    let scenario = toast_scenario(notification, !buttons.is_empty());
    if !scenario.is_empty() {
        w.write_attribute(&utf16("scenario"), &utf16(scenario));
    } else if !transient {
        w.write_attribute(&utf16("duration"), &utf16("long"));
    }

    w.write_start_element(&utf16("visual"));
    w.write_start_element(&utf16("binding"));
    w.write_attribute(&utf16("template"), &utf16("ToastGeneric"));
    w.write_start_element(&utf16("text"));
    w.write_characters(&utf16(&xml_safe(&notification.summary)));
    w.write_end_element(); // text
    let body = xml_safe(&notification.body);
    if !body.is_empty() {
        w.write_start_element(&utf16("text"));
        w.write_characters(&utf16(&body));
        w.write_end_element(); // text
    }
    w.write_end_element(); // binding
    w.write_end_element(); // visual

    if !buttons.is_empty() {
        w.write_start_element(&utf16("actions"));
        for (key, label) in &buttons {
            w.write_start_element(&utf16("action"));
            w.write_attribute(&utf16("content"), &utf16(&xml_safe(label)));
            w.write_attribute(&utf16("arguments"), &utf16(&toast_arguments(id, key)));
            w.write_attribute(&utf16("activationType"), &utf16("foreground"));
            w.write_end_element(); // action
        }
        w.write_end_element(); // actions
    }

    if suppress_sound {
        w.write_start_element(&utf16("audio"));
        w.write_attribute(&utf16("silent"), &utf16("true"));
        w.write_end_element(); // audio
    } else {
        let sound = toast_sound(notification);
        if !sound.is_empty() {
            w.write_start_element(&utf16("audio"));
            w.write_attribute(
                &utf16("src"),
                &utf16(&format!("ms-winsoundevent:Notification.{sound}")),
            );
            if toast_loops_its_sound(notification) {
                w.write_attribute(&utf16("loop"), &utf16("true"));
            }
            w.write_end_element(); // audio
        }
    }
    w.write_end_element(); // toast

    String::from_utf8(w.into_bytes()).unwrap_or_default()
}

/// True when the toast loops its sound by itself: an alarm toast (with buttons) whose sound event
/// starts with `"Looping."`.
pub fn toast_loops_its_sound(notification: &DesktopNotification) -> bool {
    toast_sound(notification).starts_with("Looping.")
        && toast_scenario(notification, !toast_buttons(notification).is_empty()) == "alarm"
}

/// True when toasts may be shown: the `AppUserModelID` is registered and Windows has not disabled
/// them (`ToastSetting::Unknown` counts as allowed so the first toast can be sent).
pub fn toasts_allowed(registered: bool, setting: ToastSetting) -> bool {
    registered && matches!(setting, ToastSetting::Enabled | ToastSetting::Unknown)
}
