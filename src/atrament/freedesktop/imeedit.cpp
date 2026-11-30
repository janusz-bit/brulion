#include "freedesktop/imeedit.h"

#include "freedesktop/xkbinput.h"

#include <algorithm>

namespace brulion::atrament::freedesktop {

namespace {

// UTF-8 bytes of a code point given by its lead byte; UTF-16 units of the one at `i`.
int utf8Length(unsigned char lead)
{
    return lead < 0x80 ? 1 : lead < 0xe0 ? 2 : lead < 0xf0 ? 3 : 4;
}
bool isHighSurrogate(char16_t u)
{
    return u >= 0xd800 && u < 0xdc00;
}
int utf8Bytes(std::u16string_view s, std::size_t i)
{
    const char16_t u = s[i];
    return u < 0x80 ? 1 : u < 0x800 ? 2 : isHighSurrogate(u) && i + 1 < s.size() ? 4 : 3;
}
int units(std::u16string_view s, std::size_t i)
{
    return isHighSurrogate(s[i]) && i + 1 < s.size() ? 2 : 1;
}

// The longest end of `text` (whole characters) of at most `budget` bytes, and its first unit.
std::size_t tailWithin(std::u16string_view text, int budget)
{
    std::size_t start = text.size();
    while (start > 0) {
        std::size_t prev = start - 1;
        if (prev > 0 && isHighSurrogate(text[prev - 1]))
            --prev; // (a pair: both units)
        const int bytes = utf8Bytes(text, prev);
        if (bytes > budget)
            break;
        budget -= bytes;
        start = prev;
    }
    return start;
}
// The longest start of `text` of at most `budget` bytes: its end.
std::size_t headWithin(std::u16string_view text, int budget)
{
    std::size_t end = 0;
    while (end < text.size() && utf8Bytes(text, end) <= budget) {
        budget -= utf8Bytes(text, end);
        end += std::size_t(units(text, end));
    }
    return end;
}

// The units of the last `bytes` before `at`, the first `bytes` after it (whole characters).
int unitsBefore(InputHandler &h, int at, std::uint32_t bytes)
{
    const int from = std::max(0, at - int(bytes)); // (a unit is at least a byte)
    const std::u16string before = h.textForRange({from, at});
    return int(before.size() - tailWithin(before, int(bytes)));
}
int unitsAfter(InputHandler &h, int at, std::uint32_t bytes)
{
    const int to = std::min(h.textLength(), at + int(bytes));
    return int(headWithin(h.textForRange({at, to}), int(bytes)));
}

void deleteAround(InputHandler &h, std::uint32_t before, std::uint32_t after)
{
    const std::optional<InputHandler::Selection> s = h.selection();
    if (!s || (before == 0 && after == 0))
        return;
    const Range sel = s->range();
    // (After first: the offsets before it stay.) The selection itself stays, moved by what went.
    const int afterUnits = unitsAfter(h, sel.end, after);
    if (afterUnits > 0)
        h.replaceText(Range{sel.end, sel.end + afterUnits}, u"");
    const int beforeUnits = unitsBefore(h, sel.start, before);
    if (beforeUnits > 0)
        h.replaceText(Range{sel.start - beforeUnits, sel.start}, u"");
    h.setSelection({s->anchor - beforeUnits, s->focus - beforeUnits});
}

} // namespace

int unitsInBytes(std::string_view utf8, int bytes)
{
    int count = 0;
    for (std::size_t i = 0; i < utf8.size() && int(i) < bytes;) {
        const int n = utf8Length(static_cast<unsigned char>(utf8[i]));
        count += n == 4 ? 2 : 1;
        i += std::size_t(n);
    }
    return count;
}

int bytesInUnits(std::u16string_view utf16, int count)
{
    int bytes = 0;
    for (std::size_t i = 0; i < utf16.size() && int(i) < count; i += std::size_t(units(utf16, i)))
        bytes += utf8Bytes(utf16, i);
    return bytes;
}

void applyImeEvents(InputHandler &h, const ImeEvents &e)
{
    if (h.markedRange())
        h.replaceText(std::nullopt, u""); // the old preedit gone, the caret where it began
    deleteAround(h, e.deleteBefore, e.deleteAfter);
    if (e.commit)
        h.replaceText(std::nullopt, utf16FromUtf8(*e.commit));
    if (!e.preedit || e.preedit->empty())
        return;
    const std::u16string text = utf16FromUtf8(*e.preedit);
    std::optional<Range> caret;
    if (e.preeditCursorBegin >= 0 && e.preeditCursorEnd >= 0) {
        const int a = unitsInBytes(*e.preedit, e.preeditCursorBegin);
        const int b = unitsInBytes(*e.preedit, e.preeditCursorEnd);
        caret = Range{std::min(a, b), std::max(a, b)};
    }
    h.replaceAndMarkText(std::nullopt, text, caret);
}

std::optional<Surrounding> surroundingOf(InputHandler &h, int maxBytes)
{
    const std::optional<InputHandler::Selection> s = h.selection();
    if (!s)
        return std::nullopt;
    const Range sel = s->range();
    const int length = h.textLength();
    // The preedit left out: the text before and after it, the selection outside it.
    const Range marked = h.markedRange().value_or(Range{sel.start, sel.start});
    const auto clip = [&](int at) { return at <= marked.start ? at : std::max(marked.start, at - marked.length()); };
    const int windowStart = std::max(0, sel.start - maxBytes);
    const int windowEnd = std::min(length, sel.end + maxBytes);
    std::u16string text = h.textForRange({windowStart, std::max(windowStart, marked.start)})
                          + h.textForRange({std::min(windowEnd, marked.end), windowEnd});
    const int a = clip(s->anchor) - windowStart;
    const int f = clip(s->focus) - windowStart;
    const int from = std::min(a, f);
    const int to = std::max(a, f);
    // Within the budget: the selection, then as much before as after it.
    const std::u16string_view all(text);
    const int selectionBytes = bytesInUnits(all.substr(std::size_t(from)), to - from);
    const int budget = std::max(0, maxBytes - selectionBytes);
    const std::size_t start = tailWithin(all.substr(0, std::size_t(from)), budget / 2);
    const int beforeBytes = bytesInUnits(all.substr(start), from - int(start));
    const std::size_t end = std::size_t(to) + headWithin(all.substr(std::size_t(to)), budget - beforeBytes);
    const std::u16string_view kept = all.substr(start, end - start);
    Surrounding out;
    out.text = utf8FromUtf16(kept);
    out.anchor = bytesInUnits(kept, a - int(start));
    out.cursor = bytesInUnits(kept, f - int(start));
    return out;
}

ContentType contentTypeOf(InputHandler::Purpose purpose)
{
    // zwp_text_input_v3's content_hint and content_purpose values.
    constexpr std::uint32_t completion = 0x1, spellcheck = 0x2, autoCapitalization = 0x4, hiddenText = 0x40,
                            sensitiveData = 0x80, multiline = 0x200;
    constexpr std::uint32_t normal = 0, number = 3, url = 5, email = 6, password = 8;
    constexpr std::uint32_t prose = completion | spellcheck | autoCapitalization;
    switch (purpose) {
    case InputHandler::Purpose::Url: return {completion, url};
    case InputHandler::Purpose::Email: return {completion, email};
    case InputHandler::Purpose::Number: return {0, number};
    case InputHandler::Purpose::Password: return {hiddenText | sensitiveData, password};
    case InputHandler::Purpose::Multiline: return {prose | multiline, normal};
    case InputHandler::Purpose::Search: return {0, normal}; // (no completion: every letter as typed)
    case InputHandler::Purpose::Text: break;
    }
    return {prose, normal};
}

} // namespace brulion::atrament::freedesktop
