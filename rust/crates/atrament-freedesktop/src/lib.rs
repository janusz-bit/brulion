//! Atrament on the Linux desktop (`src/atrament/freedesktop`, ported; docs/RUST.md Phase 8): the
//! programs started for the desktop's services (`launch`) and how the user set the desktop to look
//! (`appearance`), the portal's file picker (`filechooser`) — what the winit host takes from the
//! desktop beside winit. The C++'s own event
//! loop, IBus, XKB and AT-SPI bridges are not ported: winit and AccessKit are those in Rust.
#![forbid(unsafe_code)]

pub mod appearance;
pub mod filechooser;
pub mod launch;

pub use appearance::{
    appearance_from, read_portal_appearance, read_portal_button_layout, title_bar_buttons_from,
};
pub use filechooser::{path_from_uri, pick_files_portal, portal_available};
pub use launch::{open_with_xdg_open, start_detached};
