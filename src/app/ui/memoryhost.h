#pragma once
// MemoryHost — what MemoryPolicy (memorypolicy.h) knows of the app's windows, and how what they hold
// is given back (docs/ATRAMENT.md "The app's entry", M4's gate: the policy without Qt Quick). The Qt
// Quick app's is QuickMemoryHost (quickmemoryhost.h: the application's state, its windows, the QML
// engine); a host knows nothing of the policy — MemoryPolicy::setHost sets its callbacks.
#include <functional>

namespace brulion::ui {

struct MemoryHost {
    virtual ~MemoryHost() = default;

    // The app: in front; shown but another program in front (or not active); no window shown.
    enum class Presence { InFront, Shown, Away };
    virtual Presence presence() const = 0;
    // What the windows and the engine cached goes (`hidden`: no window is shown — a window nobody
    // sees may give up its graphics too).
    virtual void releaseCaches(bool hidden) = 0;

    // Set by the policy (setHost): the presence may have changed; the user did something (a key,
    // a click, a touch, the wheel).
    std::function<void()> changed;
    std::function<void()> used;
};

} // namespace brulion::ui
