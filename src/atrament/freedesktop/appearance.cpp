#include "freedesktop/appearance.h"

#if defined(ATRAMENT_DBUS)
#include "freedesktop/sessionbus.h"
#endif

#include <algorithm>
#include <cstdint>

namespace brulion::atrament::freedesktop {

namespace {

std::optional<TitleButton> titleButtonNamed(std::string_view name)
{
    if (name == "minimize")
        return TitleButton::Minimize;
    if (name == "maximize")
        return TitleButton::Maximize;
    if (name == "close")
        return TitleButton::Close;
    return std::nullopt; // (appmenu, icon, spacer…)
}

std::vector<TitleButton> titleButtonsIn(std::string_view side)
{
    std::vector<TitleButton> out;
    while (!side.empty()) {
        const std::size_t comma = std::min(side.find(','), side.size());
        if (const std::optional<TitleButton> b = titleButtonNamed(side.substr(0, comma)))
            out.push_back(*b);
        side.remove_prefix(std::min(comma + 1, side.size()));
    }
    return out;
}

} // namespace

TitleBarButtons titleBarButtonsFrom(std::string_view layout)
{
    const std::size_t colon = layout.find(':');
    if (layout.empty() || colon == std::string_view::npos)
        return {};
    return {titleButtonsIn(layout.substr(0, colon)), titleButtonsIn(layout.substr(colon + 1))};
}

Appearance appearanceFrom(std::optional<std::uint32_t> colorScheme, std::optional<std::uint32_t> contrast,
                          std::optional<bool> enableAnimations, std::optional<double> textScalingFactor)
{
    Appearance a;
    a.dark = colorScheme == 1u;
    a.highContrast = contrast == 1u;
    a.reducedMotion = enableAnimations == false;
    if (textScalingFactor && *textScalingFactor >= 0.5 && *textScalingFactor <= 4)
        a.textScale = float(*textScalingFactor);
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

} // namespace

// A string setting (its value copied before the reply goes).
static std::optional<std::string> readString(DBusConnection *bus, const char *space, const char *key)
{
    DBusMessage *call =
            dbus_message_new_method_call("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop",
                                         "org.freedesktop.portal.Settings", "ReadOne");
    dbus_message_append_args(call, DBUS_TYPE_STRING, &space, DBUS_TYPE_STRING, &key, DBUS_TYPE_INVALID);
    DBusMessage *reply = dbus_connection_send_with_reply_and_block(bus, call, 1000, nullptr);
    dbus_message_unref(call);
    std::optional<std::string> value;
    DBusMessageIter it, variant;
    if (reply && dbus_message_iter_init(reply, &it) && dbus_message_iter_get_arg_type(&it) == DBUS_TYPE_VARIANT) {
        dbus_message_iter_recurse(&it, &variant);
        const char *s = nullptr;
        if (dbus_message_iter_get_arg_type(&variant) == DBUS_TYPE_STRING)
            dbus_message_iter_get_basic(&variant, &s);
        if (s)
            value = s;
    }
    if (reply)
        dbus_message_unref(reply);
    return value;
}

TitleBarButtons readPortalButtonLayout(const std::string &address)
{
    DBusConnection *bus = openSessionBus(address);
    if (!bus)
        return {};
    const std::optional<std::string> layout = readString(bus, "org.gnome.desktop.wm.preferences", "button-layout");
    dbus_connection_close(bus);
    dbus_connection_unref(bus);
    return layout ? titleBarButtonsFrom(*layout) : TitleBarButtons{};
}

Appearance readPortalAppearance(const std::string &address)
{
    DBusConnection *bus = openSessionBus(address);
    if (!bus)
        return {};
    const std::optional<std::uint32_t> scheme =
            readOne<std::uint32_t>(bus, "org.freedesktop.appearance", "color-scheme", DBUS_TYPE_UINT32);
    const std::optional<std::uint32_t> contrast =
            readOne<std::uint32_t>(bus, "org.freedesktop.appearance", "contrast", DBUS_TYPE_UINT32);
    const std::optional<dbus_bool_t> animations =
            readOne<dbus_bool_t>(bus, "org.gnome.desktop.interface", "enable-animations", DBUS_TYPE_BOOLEAN);
    const std::optional<double> scale =
            readOne<double>(bus, "org.gnome.desktop.interface", "text-scaling-factor", DBUS_TYPE_DOUBLE);
    dbus_connection_close(bus);
    dbus_connection_unref(bus);
    return appearanceFrom(scheme, contrast, animations ? std::optional<bool>(*animations != 0) : std::nullopt, scale);
}

#else

Appearance readPortalAppearance(const std::string &)
{
    return {};
}

TitleBarButtons readPortalButtonLayout(const std::string &)
{
    return {};
}

#endif

} // namespace brulion::atrament::freedesktop
