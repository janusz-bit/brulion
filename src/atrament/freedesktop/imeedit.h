#pragma once
// An input method's edits as Wayland's text-input-v3 and IBus deliver them (docs/ATRAMENT.md "M4:
// Wayland in full", "M4: X11"), applied to the focused element's InputHandler — the pure part of
// both platforms' input methods, tested without one. The protocol counts UTF-8 bytes; the handler
// counts UTF-16 code units of its text.
#include "ui/platform.h"

#include <cstdint>
#include <optional>
#include <string>
#include <string_view>

namespace brulion::atrament::freedesktop {

// What one `done` brings: the new preedit (its caret as byte offsets in it; -1: hidden), a
// committed string, and how many bytes around the selection to delete.
struct ImeEvents {
    std::optional<std::string> preedit;
    int preeditCursorBegin = 0;
    int preeditCursorEnd = 0;
    std::optional<std::string> commit;
    std::uint32_t deleteBefore = 0;
    std::uint32_t deleteAfter = 0;
    // No preedit, commit nor deletion: the input method acknowledging the state it was sent (which
    // ends a preedit shown, and changes nothing else).
    bool empty() const { return !preedit && !commit && deleteBefore == 0 && deleteAfter == 0; }
};

// Applied in the protocol's order: the old preedit removed, the surrounding text deleted (around
// the selection, which stays), the commit inserted in place of the selection, the new preedit
// marked where the caret is.
void applyImeEvents(InputHandler &handler, const ImeEvents &events);

// The text around the selection as the input method sees it: at most `maxBytes` of UTF-8 (whole
// characters, the selection kept whole where it fits), the preedit left out; the caret and the
// anchor as byte offsets in it.
struct Surrounding {
    std::string text;
    int cursor = 0;
    int anchor = 0;
    bool operator==(const Surrounding &) const = default;
};
std::optional<Surrounding> surroundingOf(InputHandler &handler, int maxBytes = 4000);

// zwp_text_input_v3's content type for a field's purpose: {hint, purpose} as the protocol's enums.
struct ContentType {
    std::uint32_t hint = 0;
    std::uint32_t purpose = 0;
    bool operator==(const ContentType &) const = default;
};
ContentType contentTypeOf(InputHandler::Purpose purpose);

// Byte offsets of UTF-8 and code-unit offsets of UTF-16 counted over the same characters: the
// units in the first `bytes` of `utf8`, the bytes of the first `units` of `utf16` (a count ending
// inside a character takes all of it).
int unitsInBytes(std::string_view utf8, int bytes);
int bytesInUnits(std::u16string_view utf16, int units);

} // namespace brulion::atrament::freedesktop
