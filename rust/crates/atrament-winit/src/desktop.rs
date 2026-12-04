//! What the host asks of the Linux desktop beside winit (`freedesktop/`, `wayland/decorations.cpp`):
//! whether the compositor draws the windows' frames, the portal's appearance and title-bar layout,
//! the app for a URL.

use atrament_ui::platform::{Appearance, TitleBarButtons};
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, QueueHandle};

struct Globals(Vec<String>);

impl Dispatch<wl_registry::WlRegistry, ()> for Globals {
    fn event(
        state: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global { interface, .. } = event {
            state.0.push(interface);
        }
    }
}

/// Whether the Wayland compositor the app connects to draws server-side decorations
/// (`zxdg_decoration_manager_v1` among its globals: KDE, sway, wlroots; not GNOME, not weston) —
/// asked on a connection of its own; true when it cannot be told (a WAYLAND_SOCKET handed over).
pub(crate) fn wayland_server_decorations() -> bool {
    let Ok(connection) = Connection::connect_to_env() else {
        return true;
    };
    let mut queue = connection.new_event_queue();
    let _registry = connection.display().get_registry(&queue.handle(), ());
    let mut globals = Globals(Vec::new());
    if queue.roundtrip(&mut globals).is_err() {
        return true;
    }
    globals.0.iter().any(|g| g == "zxdg_decoration_manager_v1")
}

/// The portal's appearance and GNOME's title-bar layout (the defaults without a portal), read on
/// the calling thread (a second at most per setting).
pub(crate) fn settings() -> (Appearance, TitleBarButtons) {
    (
        atrament_freedesktop::read_portal_appearance(""),
        atrament_freedesktop::read_portal_button_layout(""),
    )
}

pub(crate) fn open_url(url: &str) -> bool {
    atrament_freedesktop::open_with_xdg_open(url)
}
