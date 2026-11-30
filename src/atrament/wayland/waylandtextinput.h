#pragma once
// The input method on Wayland (docs/ATRAMENT.md "M4: Wayland in full"): the seat's
// zwp_text_input_v3 — enabled while the window it entered has a focused element taking text, its
// state (the surrounding text, the caret's rectangle, the content type) sent when it changes, the
// input method's edits applied to that element at each `done` (imeedit.h).
#include "freedesktop/imeedit.h"

#include <cstdint>
#include <functional>
#include <optional>

struct wl_display;
struct wl_seat;
struct wl_surface;
struct zwp_text_input_manager_v3;
struct zwp_text_input_v3;

namespace brulion::atrament::wayland {

using freedesktop::ContentType;
using freedesktop::ImeEvents;
using freedesktop::Surrounding;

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
    // A frame of the window asked for (its state is sent from it, laid out).
    std::function<void(Target)> requestFrame;

    void attach(wl_display *display, zwp_text_input_manager_v3 *manager, wl_seat *seat);
    void detach(); // (before the display goes; again: nothing)
    bool available() const { return m_input; }

    // A window's focused element or its state changed (each frame): sent when enabling, once in
    // reply to each done (from the frame after it: the caret's rectangle laid out), and when the
    // text, the selection or the content type differ — not for the rectangle alone, so a done gets
    // one commit and the input method's serials keep up.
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
    InputHandler *handler() const; // the entered window's focused element's
    // Not sent yet, or its text, selection or content type differ (the rectangle alone does not).
    bool differs(const State &state) const;
    void send(const State &state, bool enable);
    void disable();

    wl_display *m_display = nullptr;
    zwp_text_input_v3 *m_input = nullptr;
    Target m_window = nullptr;   // the window the text input entered
    std::optional<State> m_sent; // enabled: what the compositor was told last
    ImeEvents m_pending;
    bool m_applying = false;
    bool m_replyDue = false; // a done applied, its commit not sent yet
};

} // namespace brulion::atrament::wayland
