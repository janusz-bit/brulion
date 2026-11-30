#pragma once
// How the user set the Linux desktop to look and move (docs/ATRAMENT.md "M4: the desktop's
// appearance"), as xdg-desktop-portal's Settings tell it to every toolkit: the colour scheme
// (org.freedesktop.appearance color-scheme: 1 prefers dark), the contrast (contrast: 1 high) and
// animations (org.gnome.desktop.interface enable-animations, which GNOME's and other portals
// expose). A view follows them (its colours, no animations). The same shape as Win32's.
#include <cstdint>
#include <optional>
#include <string>

namespace brulion::atrament::freedesktop {

struct SystemAppearance {
    bool dark = false;
    bool highContrast = false;
    bool reducedMotion = false;
    bool operator==(const SystemAppearance &) const = default;
};

// From the settings as read (nullopt: the portal does not have it — the default).
SystemAppearance appearanceFrom(std::optional<std::uint32_t> colorScheme, std::optional<std::uint32_t> contrast,
                                std::optional<bool> enableAnimations);

// The portal's settings on the session bus (DBUS_SESSION_BUS_ADDRESS; `address` for tests), read
// once, a second at most; the defaults without a session bus, a portal or D-Bus in the build.
SystemAppearance readPortalAppearance(const std::string &address = {});

} // namespace brulion::atrament::freedesktop
