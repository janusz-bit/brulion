#pragma once
// The session's D-Bus for the Linux platforms' desktop services (the portal's settings, IBus,
// the accessibility bus's address): `address`, or DBUS_SESSION_BUS_ADDRESS as it is now — libdbus's
// own lookup keeps the first address it saw for the process — as a private connection registered
// with the bus; null without one. (libdbus only: the platforms built with it.)
#include <dbus/dbus.h>

#include <cstdlib>
#include <string>

namespace brulion::atrament::freedesktop {

inline DBusConnection *openSessionBus(const std::string &address)
{
    const char *env = std::getenv("DBUS_SESSION_BUS_ADDRESS");
    const std::string use = !address.empty() ? address : env ? env : "";
    DBusConnection *c = use.empty() ? nullptr : dbus_connection_open_private(use.c_str(), nullptr);
    if (c && !dbus_bus_register(c, nullptr)) {
        dbus_connection_close(c);
        dbus_connection_unref(c);
        return nullptr;
    }
    if (c)
        dbus_connection_set_exit_on_disconnect(c, false);
    return c;
}

} // namespace brulion::atrament::freedesktop
