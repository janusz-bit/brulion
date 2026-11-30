#pragma once
// How the user set the Linux desktop to look and move (docs/ATRAMENT.md "M4: the desktop's
// appearance"), as xdg-desktop-portal's Settings tell it to every toolkit: the colour scheme
// (org.freedesktop.appearance color-scheme: 1 prefers dark), the contrast (contrast: 1 high) and
// animations and the text's scale (org.gnome.desktop.interface enable-animations and
// text-scaling-factor, which GNOME's and other portals expose) — the core's Appearance
// (ui/platform.h), each platform window's appearance().
#include "ui/platform.h"

#include <cstdint>
#include <optional>
#include <string>

namespace brulion::atrament::freedesktop {

// From the settings as read (nullopt: the portal does not have it — the default; a text scale
// outside 0.5–4: 1).
Appearance appearanceFrom(std::optional<std::uint32_t> colorScheme, std::optional<std::uint32_t> contrast,
                          std::optional<bool> enableAnimations, std::optional<double> textScalingFactor = std::nullopt);

// The portal's settings on the session bus (DBUS_SESSION_BUS_ADDRESS; `address` for tests), read
// once, a second at most; the defaults without a session bus, a portal or D-Bus in the build.
Appearance readPortalAppearance(const std::string &address = {});

} // namespace brulion::atrament::freedesktop
