#pragma once
// The input method on X11 (docs/ATRAMENT.md "M4: X11"): IBus's D-Bus protocol through its portal
// (org.freedesktop.portal.IBus on the session bus), which IBus and fcitx5 (its IBus frontend) both
// serve — an input context the platform gives the focused field's keys to (ProcessKeyEvent) and
// tells where the caret is and what is around it; what the input method answers (CommitText,
// UpdatePreeditText, DeleteSurroundingText) comes back as imeedit's edits. No portal on the bus:
// no input method, the platform's own keys.
#include "freedesktop/imeedit.h"

#include <chrono>
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <string_view>

namespace brulion::atrament::freedesktop {

// --- the pure parts

// IBus counts characters (code points); the edits count UTF-8 bytes of the text they name.
int bytesOfChars(std::string_view utf8, int chars);
int charsOfBytes(std::string_view utf8, int bytes);

// An input method's answer as imeedit's edits: a commit, a preedit with its caret (in characters;
// not visible: none), a deletion around the caret (its offset and length in characters, against
// `surrounding` and the caret in it, in bytes).
ImeEvents commitEvents(std::string_view text);
ImeEvents preeditEvents(std::string_view text, std::uint32_t cursorChars, bool visible);
ImeEvents deletionEvents(std::int32_t offsetChars, std::uint32_t chars, std::string_view surrounding, int cursorBytes);

// IBus's modifier state of X's (shift 1, lock 2, control 4, mod1–5, the release bit 1 << 30).
std::uint32_t ibusState(std::uint16_t xState, bool released);

// --- the context

class IbusContext {
public:
    // An input context of the portal on the session bus (`sessionAddress` for tests); null without
    // a portal.
    static std::unique_ptr<IbusContext> create(const std::string &clientName, const std::string &sessionAddress = {});
    ~IbusContext();
    IbusContext(const IbusContext &) = delete;
    IbusContext &operator=(const IbusContext &) = delete;

    // What the input method sends: edits for the focused field, and keys it gives back.
    std::function<void(const ImeEvents &)> edited;
    std::function<void(std::uint32_t keysym, std::uint32_t keycode, std::uint32_t state)> forwarded;

    void focusIn();
    void focusOut();
    // The caret's rectangle on the screen (device px), where the candidate window goes.
    void setCursorLocation(int x, int y, int width, int height);
    void setSurroundingText(const Surrounding &surrounding);
    // A key for the input method (X's keysym, the evdev code, X's state): whether it took it. Its
    // edits come through `edited` (during the call or at the next dispatch).
    bool processKey(std::uint32_t keysym, std::uint32_t evdev, std::uint16_t xState, bool released,
                    std::chrono::milliseconds timeout = std::chrono::milliseconds(500));

    int fd() const;
    void dispatch();

    struct State;
    // (The signals' handler: the surrounding text a deletion counts in.)
    const State &stateForSignals() const;

private:
    IbusContext();
    std::unique_ptr<State> m;
};

} // namespace brulion::atrament::freedesktop
