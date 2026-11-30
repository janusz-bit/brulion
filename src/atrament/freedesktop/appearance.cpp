#include "freedesktop/appearance.h"

#if defined(ATRAMENT_DBUS)
#include <dbus/dbus.h>
#endif

#include <cstdint>

namespace brulion::atrament::freedesktop {

SystemAppearance appearanceFrom(std::optional<std::uint32_t> colorScheme, std::optional<std::uint32_t> contrast,
                                std::optional<bool> enableAnimations)
{
    SystemAppearance a;
    a.dark = colorScheme == 1u;
    a.highContrast = contrast == 1u;
    a.reducedMotion = enableAnimations == false;
    return a;
}

#if defined(ATRAMENT_DBUS)

namespace {

// A setting's value through Settings.ReadOne (a variant); nullopt when the portal has none or it is
// of another type.
template<class T>
std::optional<T> readOne(DBusConnection *bus, const char *space, const char *key, int type)
{
    DBusMessage *call =
            dbus_message_new_method_call("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop",
                                         "org.freedesktop.portal.Settings", "ReadOne");
    if (!call)
        return std::nullopt;
    dbus_message_append_args(call, DBUS_TYPE_STRING, &space, DBUS_TYPE_STRING, &key, DBUS_TYPE_INVALID);
    DBusMessage *reply = dbus_connection_send_with_reply_and_block(bus, call, 1000, nullptr);
    dbus_message_unref(call);
    if (!reply)
        return std::nullopt;
    std::optional<T> value;
    DBusMessageIter it, variant;
    if (dbus_message_iter_init(reply, &it) && dbus_message_iter_get_arg_type(&it) == DBUS_TYPE_VARIANT) {
        dbus_message_iter_recurse(&it, &variant);
        if (dbus_message_iter_get_arg_type(&variant) == type) {
            T v{};
            dbus_message_iter_get_basic(&variant, &v);
            value = v;
        }
    }
    dbus_message_unref(reply);
    return value;
}

DBusConnection *open(const std::string &address)
{
    if (address.empty())
        return dbus_bus_get_private(DBUS_BUS_SESSION, nullptr);
    DBusConnection *c = dbus_connection_open_private(address.c_str(), nullptr);
    if (c && !dbus_bus_register(c, nullptr)) {
        dbus_connection_close(c);
        dbus_connection_unref(c);
        return nullptr;
    }
    return c;
}

} // namespace

SystemAppearance readPortalAppearance(const std::string &address)
{
    DBusConnection *bus = open(address);
    if (!bus)
        return {};
    dbus_connection_set_exit_on_disconnect(bus, false);
    const std::optional<std::uint32_t> scheme =
            readOne<std::uint32_t>(bus, "org.freedesktop.appearance", "color-scheme", DBUS_TYPE_UINT32);
    const std::optional<std::uint32_t> contrast =
            readOne<std::uint32_t>(bus, "org.freedesktop.appearance", "contrast", DBUS_TYPE_UINT32);
    const std::optional<dbus_bool_t> animations =
            readOne<dbus_bool_t>(bus, "org.gnome.desktop.interface", "enable-animations", DBUS_TYPE_BOOLEAN);
    dbus_connection_close(bus);
    dbus_connection_unref(bus);
    return appearanceFrom(scheme, contrast, animations ? std::optional<bool>(*animations != 0) : std::nullopt);
}

#else

SystemAppearance readPortalAppearance(const std::string &)
{
    return {};
}

#endif

} // namespace brulion::atrament::freedesktop
