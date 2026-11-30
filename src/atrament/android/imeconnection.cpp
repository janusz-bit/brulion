#include "android/imeconnection.h"

#include <algorithm>

namespace brulion::atrament::droid {

namespace {

bool isHigh(char16_t c)
{
    return c >= 0xD800 && c < 0xDC00;
}
bool isLow(char16_t c)
{
    return c >= 0xDC00 && c < 0xE000;
}

// `offset` moved back (or on) off the middle of a surrogate pair of the handler's text.
int snapBack(InputHandler &h, int offset)
{
    if (offset <= 0 || offset >= h.textLength())
        return offset;
    const std::u16string pair = h.textForRange({offset - 1, offset + 1});
    return pair.size() == 2 && isHigh(pair[0]) && isLow(pair[1]) ? offset - 1 : offset;
}

int snapOn(InputHandler &h, int offset)
{
    return snapBack(h, offset) == offset ? offset : offset + 1;
}

Range selectionOf(InputHandler &h)
{
    return h.selection().value_or(InputHandler::Selection{}).range();
}

// An offset after the text of `gone` was taken out.
int shifted(int offset, Range gone)
{
    if (offset <= gone.start)
        return offset;
    return offset - (std::min(offset, gone.end) - gone.start);
}

} // namespace

ImeConnection::ImeConnection(std::function<InputHandler *()> handler) : m_handler(std::move(handler)) { }

void ImeConnection::placeCaretAround(Range inserted, int newCursorPosition, InputHandler &h)
{
    const int wanted =
            newCursorPosition > 0 ? inserted.end + newCursorPosition - 1 : inserted.start + newCursorPosition;
    const int caret = std::clamp(wanted, 0, h.textLength());
    if (h.selection() != InputHandler::Selection{caret, caret})
        h.setSelection({caret, caret});
}

// Text in place of the composition (else of the selection): committed, or composing.
bool ImeConnection::insert(std::u16string_view text, int newCursorPosition, bool composing)
{
    InputHandler *h = handler();
    if (!h)
        return false;
    const std::optional<Range> marked = h->markedRange();
    const int start = marked ? marked->start : selectionOf(*h).start;
    if (composing)
        h->replaceAndMarkText(std::nullopt, text, std::nullopt);
    else
        h->replaceText(std::nullopt, text);
    placeCaretAround({start, start + int(text.size())}, newCursorPosition, *h);
    return true;
}

bool ImeConnection::commitText(std::u16string_view text, int newCursorPosition)
{
    return insert(text, newCursorPosition, false);
}

bool ImeConnection::setComposingText(std::u16string_view text, int newCursorPosition)
{
    return insert(text, newCursorPosition, true);
}

bool ImeConnection::setComposingRegion(int start, int end)
{
    InputHandler *h = handler();
    if (!h)
        return false;
    const int length = h->textLength();
    const Range r{std::clamp(std::min(start, end), 0, length), std::clamp(std::max(start, end), 0, length)};
    if (r.isEmpty()) {
        h->unmarkText();
        return true;
    }
    // The text stays as it is, marked; the caret where it was.
    const std::optional<InputHandler::Selection> selection = h->selection();
    h->replaceAndMarkText(r, h->textForRange(r), std::nullopt);
    if (selection)
        h->setSelection(*selection);
    return true;
}

bool ImeConnection::finishComposingText()
{
    InputHandler *h = handler();
    if (!h)
        return false;
    if (h->markedRange())
        h->unmarkText();
    return true;
}

bool ImeConnection::deleteAround(Range before, Range after, InputHandler &h)
{
    const std::optional<Range> marked = h.markedRange();
    const InputHandler::Selection selection = h.selection().value_or(InputHandler::Selection{});
    if (marked)
        h.unmarkText();
    if (!after.isEmpty())
        h.replaceText(after, u"");
    if (!before.isEmpty())
        h.replaceText(before, u"");
    const auto place = [&](int offset) { return shifted(shifted(offset, after), before); };
    const InputHandler::Selection kept{place(selection.anchor), place(selection.focus)};
    if (marked) {
        const Range m{place(marked->start), place(marked->end)};
        if (!m.isEmpty())
            h.replaceAndMarkText(m, h.textForRange(m), std::nullopt);
    }
    if (h.selection() != kept)
        h.setSelection(kept);
    return true;
}

bool ImeConnection::deleteSurroundingText(int beforeLength, int afterLength)
{
    InputHandler *h = handler();
    if (!h)
        return false;
    const Range sel = selectionOf(*h);
    const int from = snapBack(*h, std::max(0, sel.start - std::max(0, beforeLength)));
    const int to = snapOn(*h, std::min(h->textLength(), sel.end + std::max(0, afterLength)));
    return deleteAround({from, sel.start}, {sel.end, to}, *h);
}

bool ImeConnection::deleteSurroundingTextInCodePoints(int beforeLength, int afterLength)
{
    InputHandler *h = handler();
    if (!h)
        return false;
    const Range sel = selectionOf(*h);
    const int before = std::max(0, beforeLength);
    const int after = std::max(0, afterLength);
    // (At most two code units a code point.)
    const int readFrom = std::max(0, sel.start - 2 * before);
    const int readTo = std::min(h->textLength(), sel.end + 2 * after);
    const std::u16string beforeText = h->textForRange({readFrom, sel.start});
    const int from = sel.start - codeUnitsBefore(beforeText, int(beforeText.size()), before);
    const int to = sel.end + codeUnitsAfter(h->textForRange({sel.end, readTo}), 0, after);
    return deleteAround({from, sel.start}, {sel.end, to}, *h);
}

bool ImeConnection::setSelection(int start, int end)
{
    InputHandler *h = handler();
    if (!h)
        return false;
    const int length = h->textLength();
    h->setSelection({std::clamp(start, 0, length), std::clamp(end, 0, length)});
    return true;
}

bool ImeConnection::selectAll()
{
    InputHandler *h = handler();
    return h && setSelection(0, h->textLength());
}

// `length` code units before the selection or after it, never half a surrogate pair.
std::optional<std::u16string> ImeConnection::textBeside(int length, bool before)
{
    InputHandler *h = handler();
    if (!h)
        return std::nullopt;
    const Range sel = selectionOf(*h);
    const int n = std::max(0, length);
    const Range r = before ? Range{snapBack(*h, std::max(0, sel.start - n)), sel.start}
                           : Range{sel.end, snapOn(*h, std::min(h->textLength(), sel.end + n))};
    return h->textForRange(r);
}

std::optional<std::u16string> ImeConnection::textBeforeCursor(int length)
{
    return textBeside(length, true);
}

std::optional<std::u16string> ImeConnection::textAfterCursor(int length)
{
    return textBeside(length, false);
}

std::optional<std::u16string> ImeConnection::selectedText()
{
    InputHandler *h = handler();
    if (!h)
        return std::nullopt;
    return h->textForRange(selectionOf(*h));
}

std::optional<ExtractedText> ImeConnection::extractedText(int hintMaxChars)
{
    InputHandler *h = handler();
    if (!h)
        return std::nullopt;
    const int length = h->textLength();
    const int end = hintMaxChars > 0 ? snapOn(*h, std::min(length, hintMaxChars)) : length;
    const Range sel = selectionOf(*h);
    return ExtractedText{h->textForRange({0, end}), 0, sel.start, sel.end};
}

std::optional<ImeState> ImeConnection::state()
{
    InputHandler *h = handler();
    if (!h)
        return std::nullopt;
    const Range sel = selectionOf(*h);
    const std::optional<Range> marked = h->markedRange();
    return ImeState{sel.start, sel.end, marked ? marked->start : -1, marked ? marked->end : -1};
}

std::optional<ImeState> ImeConnection::stateToReport()
{
    if (inBatch())
        return std::nullopt;
    const std::optional<ImeState> now = state();
    if (!now || now == m_reported)
        return std::nullopt;
    m_reported = now;
    return now;
}

int codeUnitsBefore(std::u16string_view text, int offset, int count)
{
    int i = std::clamp(offset, 0, int(text.size()));
    for (int n = 0; n < count && i > 0; ++n) {
        --i;
        if (i > 0 && isLow(text[std::size_t(i)]) && isHigh(text[std::size_t(i - 1)]))
            --i;
    }
    return std::clamp(offset, 0, int(text.size())) - i;
}

int codeUnitsAfter(std::u16string_view text, int offset, int count)
{
    const int size = int(text.size());
    const int from = std::clamp(offset, 0, size);
    int i = from;
    for (int n = 0; n < count && i < size; ++n) {
        ++i;
        if (i < size && isLow(text[std::size_t(i)]) && isHigh(text[std::size_t(i - 1)]))
            ++i;
    }
    return i - from;
}

} // namespace brulion::atrament::droid
