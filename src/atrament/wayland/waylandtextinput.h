#pragma once
// The input method on Wayland (docs/ATRAMENT.md "M4: Wayland in full"): the seat's
// zwp_text_input_v3 — enabled while the window it entered has a focused element taking text, its
// state (the surrounding text, the caret's rectangle, the content type) sent when it changes, the
// input method's edits applied to that element at each `done` (imeedit.h).
#include "wayland/imeedit.h"

#include <cstdint>
#include <functional>
#include <optional>

struct wl_display;
struct wl_seat;
struct wl_surface;
struct zwp_text_input_manager_v3;
struct zwp_text_input_v3;

namespace brulion::atrament::wayland {

class TextInputV3 {
public:
    using Target = void *; // a window of the platform's
    TextInputV3() = default;
    ~TextInputV3();
    TextInputV3(const TextInputV3 &) = delete;
    TextInputV3 &operator=(const TextInputV3 &) = delete;

    // The window of a surface, and the input handler of a window's focused element (null: none).
    std::function<Target(wl_surface *)> windowOf;
    std::function<InputHandler *(Target)> handlerOf;

    void attach(wl_display *display, zwp_text_input_manager_v3 *manager, wl_seat *seat);
    void detach(); // (before the display goes; again: nothing)
    bool available() const { return m_input; }

    // A window's focused element or its state changed (each frame): sent if it differs.
    void update(Target window);
    // A window gone.
    void forget(Target window);

    // For tests: the state last committed to the compositor.
    bool enabled() const { return m_sent.has_value(); }

    // What the compositor is told: the surrounding text, the caret's rectangle, the content type.
    struct State {
        Surrounding surrounding;
        Rect cursor;
        ContentType content;
        bool operator==(const State &) const = default;
    };

private:
    friend struct TextInputEvents;
    void send(const State &state, bool enable);
    void disable();

    wl_display *m_display = nullptr;
    zwp_text_input_v3 *m_input = nullptr;
    Target m_window = nullptr;   // the window the text input entered
    std::optional<State> m_sent; // enabled: what the compositor was told last
    ImeEvents m_pending;
    bool m_applying = false;
};

} // namespace brulion::atrament::wayland
