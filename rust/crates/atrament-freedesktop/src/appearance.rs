//! How the user set the Linux desktop to look and move (`freedesktop/appearance.h`,
//! docs/ATRAMENT.md "M4: the desktop's appearance"), as xdg-desktop-portal's Settings tell every
//! toolkit: the colour scheme (`org.freedesktop.appearance color-scheme`: 1 prefers dark), the
//! contrast (`contrast`: 1 high), animations and the text's scale
//! (`org.gnome.desktop.interface enable-animations`, `text-scaling-factor`), and GNOME's title-bar
//! buttons (`org.gnome.desktop.wm.preferences button-layout`).

use std::time::Duration;

use atrament_ui::platform::{Appearance, TitleBarButtons, TitleButton};
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedValue, Value};

/// From the settings as read (none: the portal does not have it — the default; a text scale
/// outside 0.5–4: 1).
pub fn appearance_from(
    color_scheme: Option<u32>,
    contrast: Option<u32>,
    enable_animations: Option<bool>,
    text_scaling_factor: Option<f64>,
) -> Appearance {
    Appearance {
        dark: color_scheme == Some(1),
        high_contrast: contrast == Some(1),
        reduced_motion: enable_animations == Some(false),
        text_scale: match text_scaling_factor {
            Some(f) if (0.5..=4.0).contains(&f) => f as f32,
            _ => 1.0,
        },
    }
}

fn title_buttons_in(side: &str) -> Vec<TitleButton> {
    side.split(',')
        .filter_map(|name| match name {
            "minimize" => Some(TitleButton::Minimize),
            "maximize" => Some(TitleButton::Maximize),
            "close" => Some(TitleButton::Close),
            _ => None, // (appmenu, icon, spacer…)
        })
        .collect()
}

/// GNOME's button layout ("appmenu:minimize,maximize,close": before ':' the leading side, after it
/// the trailing one; names but minimize, maximize and close left out) as the title bar's buttons;
/// none given (or no ':'): the core's default.
pub fn title_bar_buttons_from(layout: &str) -> TitleBarButtons {
    match layout.split_once(':') {
        Some((leading, trailing)) => TitleBarButtons {
            leading: title_buttons_in(leading),
            trailing: title_buttons_in(trailing),
        },
        None => TitleBarButtons::default(),
    }
}

/// The session bus (`address`, a D-Bus address; empty: DBUS_SESSION_BUS_ADDRESS), its calls
/// answered within a second.
fn session_bus(address: &str) -> Option<Connection> {
    let builder = if address.is_empty() {
        zbus::blocking::connection::Builder::session().ok()?
    } else {
        zbus::blocking::connection::Builder::address(address).ok()?
    };
    builder.method_timeout(Duration::from_secs(1)).build().ok()
}

/// A setting's value through Settings.ReadOne; none when the portal has none.
fn read_one(bus: &Connection, namespace: &str, key: &str) -> Option<OwnedValue> {
    let reply = bus
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Settings"),
            "ReadOne",
            &(namespace, key),
        )
        .ok()?;
    reply.body().deserialize::<OwnedValue>().ok()
}

fn as_u32(v: Option<OwnedValue>) -> Option<u32> {
    match v.as_deref()? {
        Value::U32(n) => Some(*n),
        _ => None,
    }
}

fn as_bool(v: Option<OwnedValue>) -> Option<bool> {
    match v.as_deref()? {
        Value::Bool(b) => Some(*b),
        _ => None,
    }
}

fn as_f64(v: Option<OwnedValue>) -> Option<f64> {
    match v.as_deref()? {
        Value::F64(f) => Some(*f),
        _ => None,
    }
}

/// The portal's settings on the session bus (`address` for tests; empty: the session's), read
/// once, a second at most per setting; the defaults without a session bus or a portal. A value of
/// another type is not taken.
pub fn read_portal_appearance(address: &str) -> Appearance {
    let Some(bus) = session_bus(address) else {
        return Appearance::default();
    };
    appearance_from(
        as_u32(read_one(&bus, "org.freedesktop.appearance", "color-scheme")),
        as_u32(read_one(&bus, "org.freedesktop.appearance", "contrast")),
        as_bool(read_one(
            &bus,
            "org.gnome.desktop.interface",
            "enable-animations",
        )),
        as_f64(read_one(
            &bus,
            "org.gnome.desktop.interface",
            "text-scaling-factor",
        )),
    )
}

/// The portal's `org.gnome.desktop.wm.preferences button-layout` (the default without it).
pub fn read_portal_button_layout(address: &str) -> TitleBarButtons {
    let layout = session_bus(address).and_then(|bus| {
        let value = read_one(&bus, "org.gnome.desktop.wm.preferences", "button-layout")?;
        match &*value {
            Value::Str(s) => Some(s.to_string()),
            _ => None,
        }
    });
    layout.map_or_else(TitleBarButtons::default, |l| title_bar_buttons_from(&l))
}
