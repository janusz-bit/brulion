#pragma once
// Atrament's accessibility tree on the Linux desktop (docs/ATRAMENT.md "M4: AT-SPI"): the AT-SPI 2
// protocol on the accessibility bus — what Orca reads, what Accerciser and pyatspi show — for the
// Wayland and X11 platforms alike (the tree: ui/accessibility.h). Each node is an object under
// /org/a11y/atspi/accessible with the interfaces its role needs (Accessible, Component, Action,
// Text, Value); the application is the root the registry embeds; the frames' changes are its
// events. Without an accessibility bus (no at-spi2-core) nothing is exposed.
#include "ui/accessibility.h"

#include <array>
#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace brulion::atrament {
class PlatformWindow;
class Window;
} // namespace brulion::atrament

namespace brulion::atrament::freedesktop {

class EventLoop;

// --- the pure parts (tested without a bus)

// ATSPI_ROLE_* of a node (a password field: PASSWORD_TEXT; a switch: TOGGLE_BUTTON).
std::uint32_t atspiRole(Role role, const AccessibilityStates &states);
std::string_view atspiRoleName(Role role); // "push button", "check box"… (GetRoleName)

// ATSPI_STATE_* as AT-SPI's two 32-bit words; `windowActive`: the window has the keyboard.
std::array<std::uint32_t, 2> atspiStates(const AccessibilityNode &node, bool windowActive);

// The object path of a window's node (`window`: its index in the bridge; the application's root:
// .../root), and back; nullopt: not one of ours.
std::string atspiPath(int window, AccessNodeId node);
struct AtspiObject {
    int window = 0;
    AccessNodeId node = 0;
    bool operator==(const AtspiObject &) const = default;
};
std::optional<AtspiObject> atspiObjectOf(std::string_view path);
inline constexpr std::string_view kAtspiRoot = "/org/a11y/atspi/accessible/root";

// The AT-SPI interfaces a node implements.
std::vector<std::string_view> atspiInterfaces(const AccessibilityNode &node);

// The AT-SPI signals of a frame's change (Event.Object StateChanged "focused" and Event.Focus for
// the focus, "checked", PropertyChange of the name or the value, ChildrenChanged) from `node`.
struct AtspiSignal {
    const char *iface;
    const char *member;
    std::string kind;
    int detail1 = 0;
    AccessNodeId node = 0;
    bool operator==(const AtspiSignal &o) const
    {
        return std::string_view(iface) == o.iface && std::string_view(member) == o.member && kind == o.kind
               && detail1 == o.detail1 && node == o.node;
    }
};
std::vector<AtspiSignal> atspiSignals(const AccessibilityEvent &event, const AccessibilityTree &tree);

// --- the bridge

class AtspiBridge {
public:
    // Connects to the accessibility bus (its address from the session bus's org.a11y.Bus;
    // `sessionAddress` for tests) and is embedded by the registry as `appName`; null without a bus or
    // a registry.
    static std::unique_ptr<AtspiBridge> connect(const std::string &appName, const std::string &sessionAddress = {});
    ~AtspiBridge();
    AtspiBridge(const AtspiBridge &) = delete;
    AtspiBridge &operator=(const AtspiBridge &) = delete;

    // A window's tree exposed (its accessibility turned on); `host` for its title and its
    // activity. Both must outlive the bridge's use of them (unexpose first).
    void expose(PlatformWindow &host, Window &window);
    void unexpose(Window &window);
    // A frame's changes (PlatformWindow::accessibilityChanged) as AT-SPI events.
    void changed(PlatformWindow &host, const std::vector<AccessibilityEvent> &events);

    // The connection's fd (to poll) and its messages handled.
    int fd() const;
    void dispatch();

    struct State;

private:
    AtspiBridge();
    std::unique_ptr<State> m;
};

} // namespace brulion::atrament::freedesktop
