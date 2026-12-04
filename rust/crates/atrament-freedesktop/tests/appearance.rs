//! `tests/atrament/freedesktop/tst_atrament_appearance.cpp`, ported: the settings mapped (dark,
//! high contrast, animations off; the defaults when a setting is missing), and read from a portal
//! on a private session bus — a fake xdg-desktop-portal answering Settings.ReadOne as GNOME's does
//! — and from a bus without a portal. Skipped without dbus-daemon on PATH.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use atrament_freedesktop::*;
use atrament_ui::platform::{Appearance, TitleBarButtons, TitleButton};
use zbus::zvariant::{OwnedValue, Value};

#[test]
fn mapped() {
    assert_eq!(
        appearance_from(None, None, None, None),
        Appearance::default()
    );
    assert_eq!(
        appearance_from(Some(1), Some(1), Some(false), None),
        Appearance {
            dark: true,
            reduced_motion: true,
            high_contrast: true,
            text_scale: 1.0
        }
    );
    assert_eq!(
        appearance_from(None, None, None, Some(1.25)).text_scale,
        1.25
    );
    assert_eq!(appearance_from(None, None, None, Some(0.1)).text_scale, 1.0); // (nonsense)
    assert_eq!(appearance_from(None, None, None, Some(9.0)).text_scale, 1.0);
    assert_eq!(
        appearance_from(None, None, None, Some(f64::NAN)).text_scale,
        1.0
    );
    // 2: prefers light; 0: no preference.
    assert_eq!(
        appearance_from(Some(2), Some(0), Some(true), None),
        Appearance::default()
    );
    assert_eq!(
        appearance_from(Some(0), None, None, None),
        Appearance::default()
    );
}

/// GNOME's button layout: before ':' leading, after it trailing, unknown names left out.
#[test]
fn button_layouts() {
    use TitleButton::*;
    let is = |b: TitleBarButtons, leading: &[TitleButton], trailing: &[TitleButton]| {
        b.leading == leading && b.trailing == trailing
    };
    assert!(is(
        title_bar_buttons_from("appmenu:minimize,maximize,close"),
        &[],
        &[Minimize, Maximize, Close]
    ));
    assert!(is(
        title_bar_buttons_from("close,minimize:appmenu"),
        &[Close, Minimize],
        &[]
    ));
    assert!(is(title_bar_buttons_from(":close"), &[], &[Close]));
    assert!(is(
        title_bar_buttons_from("icon,spacer:maximize,,close"),
        &[],
        &[Maximize, Close]
    ));
    // No layout, or no ':': the default (minimize, maximize, close at the right).
    assert!(is(
        title_bar_buttons_from(""),
        &[],
        &[Minimize, Maximize, Close]
    ));
    assert!(is(
        title_bar_buttons_from("close"),
        &[],
        &[Minimize, Maximize, Close]
    ));
}

/// A session bus of its own (gone with the test) that activates nothing: a session bus's
/// configuration would start the desktop's real portal for a name nobody owns.
struct Bus {
    daemon: Child,
    address: String,
    dir: PathBuf,
}

impl Bus {
    fn start(name: &str) -> Option<Bus> {
        let dir = std::env::temp_dir().join(format!("atrament-bus-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        let config = dir.join("bus.conf");
        std::fs::write(
            &config,
            "<busconfig>\n  <type>session</type>\n  <listen>unix:tmpdir=/tmp</listen>\n  \
             <policy context=\"default\">\n    <allow send_destination=\"*\" eavesdrop=\"true\"/>\n    \
             <allow eavesdrop=\"true\"/>\n    <allow own=\"*\"/>\n  </policy>\n</busconfig>\n",
        )
        .ok()?;
        let mut daemon = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .spawn()
            .ok()?;
        let mut line = String::new();
        BufReader::new(daemon.stdout.take()?)
            .read_line(&mut line)
            .ok()?;
        Some(Bus {
            daemon,
            address: line.trim().to_string(),
            dir,
        })
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

type Values = Arc<Mutex<HashMap<(String, String), OwnedValue>>>;

/// org.freedesktop.portal.Settings.ReadOne over a table of values.
struct FakePortal {
    values: Values,
}

#[zbus::interface(name = "org.freedesktop.portal.Settings")]
impl FakePortal {
    fn read_one(&self, namespace: &str, key: &str) -> zbus::fdo::Result<OwnedValue> {
        let values = self.values.lock().unwrap();
        match values.get(&(namespace.to_string(), key.to_string())) {
            Some(v) => v
                .try_clone()
                .map_err(|e| zbus::fdo::Error::Failed(e.to_string())),
            None => Err(zbus::fdo::Error::Failed("no such setting".into())),
        }
    }
}

fn value(v: Value<'_>) -> OwnedValue {
    OwnedValue::try_from(v).unwrap()
}

#[test]
fn read_from_the_portal() {
    let Some(bus) = Bus::start("portal") else {
        eprintln!("SKIP: no dbus-daemon on PATH");
        return;
    };
    let values: Values = Arc::default();
    let _served = zbus::blocking::connection::Builder::address(bus.address.as_str())
        .unwrap()
        .serve_at(
            "/org/freedesktop/portal/desktop",
            FakePortal {
                values: values.clone(),
            },
        )
        .unwrap()
        .name("org.freedesktop.portal.Desktop")
        .unwrap()
        .build()
        .expect("the portal served");
    let set = |space: &str, key: &str, v: Option<OwnedValue>| {
        let k = (space.to_string(), key.to_string());
        let mut values = values.lock().unwrap();
        match v {
            Some(v) => values.insert(k, v),
            None => values.remove(&k),
        };
    };
    // GNOME dark, high contrast, animations off.
    set(
        "org.freedesktop.appearance",
        "color-scheme",
        Some(value(Value::U32(1))),
    );
    set(
        "org.freedesktop.appearance",
        "contrast",
        Some(value(Value::U32(1))),
    );
    set(
        "org.gnome.desktop.interface",
        "enable-animations",
        Some(value(Value::Bool(false))),
    );
    set(
        "org.gnome.desktop.interface",
        "text-scaling-factor",
        Some(value(Value::F64(1.5))),
    );
    assert_eq!(
        read_portal_appearance(&bus.address),
        Appearance {
            dark: true,
            reduced_motion: true,
            high_contrast: true,
            text_scale: 1.5
        }
    );
    // GNOME's buttons: close alone, at the left.
    set(
        "org.gnome.desktop.wm.preferences",
        "button-layout",
        Some(value(Value::from("close:appmenu"))),
    );
    let buttons = read_portal_button_layout(&bus.address);
    assert_eq!(buttons.leading, [TitleButton::Close]);
    assert!(buttons.trailing.is_empty());
    // A portal without the contrast nor GNOME's keys (an older or another desktop's): the rest.
    set("org.freedesktop.appearance", "contrast", None);
    set("org.gnome.desktop.interface", "enable-animations", None);
    set("org.gnome.desktop.interface", "text-scaling-factor", None);
    assert_eq!(
        read_portal_appearance(&bus.address),
        Appearance {
            dark: true,
            ..Appearance::default()
        }
    );
    // A value of another type: not taken.
    set(
        "org.freedesktop.appearance",
        "color-scheme",
        Some(value(Value::from("dark"))),
    );
    assert_eq!(read_portal_appearance(&bus.address), Appearance::default());
    set(
        "org.gnome.desktop.wm.preferences",
        "button-layout",
        Some(value(Value::U32(3))),
    );
    assert_eq!(
        read_portal_button_layout(&bus.address),
        TitleBarButtons::default()
    );
}

#[test]
fn no_portal() {
    let Some(bus) = Bus::start("none") else {
        eprintln!("SKIP: no dbus-daemon on PATH");
        return;
    };
    assert_eq!(read_portal_appearance(&bus.address), Appearance::default());
    assert_eq!(
        read_portal_appearance("unix:path=/nonexistent/bus"),
        Appearance::default()
    );
    assert_eq!(
        read_portal_button_layout("unix:path=/nonexistent/bus"),
        TitleBarButtons::default()
    );
}
