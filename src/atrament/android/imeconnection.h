#pragma once
// Android's InputConnection over the focused element's InputHandler (docs/ATRAMENT.md "M4, step
// 2"): what AtramentInputConnection (Kotlin) forwards through JNI, with Android's semantics —
// offsets in UTF-16 code units, the composing region, newCursorPosition, batch edits. Pure: built
// and tested on every platform, against a real TextInput on the test platform.
#include "ui/platform.h"

#include <functional>
#include <optional>
#include <string>
#include <string_view>

namespace brulion::atrament::droid {

// What InputMethodManager.updateSelection takes: the selection and the composing region (-1, -1:
// none).
struct ImeState {
    int selectionStart = 0;
    int selectionEnd = 0;
    int composingStart = -1;
    int composingEnd = -1;
    bool operator==(const ImeState &) const = default;
};

// ExtractedText's fields: the text (from `startOffset`), the selection relative to it.
struct ExtractedText {
    std::u16string text;
    int startOffset = 0;
    int selectionStart = 0;
    int selectionEnd = 0;
};

class ImeConnection {
public:
    // The focused element's handler at the moment of each call (nullptr: no field takes text —
    // every call then does nothing and says false, as a dead connection does).
    explicit ImeConnection(std::function<InputHandler *()> handler);

    // InputConnection's calls (their return value: whether the connection is still valid).
    bool commitText(std::u16string_view text, int newCursorPosition);
    bool setComposingText(std::u16string_view text, int newCursorPosition);
    bool setComposingRegion(int start, int end);
    bool finishComposingText();
    bool deleteSurroundingText(int beforeLength, int afterLength);
    bool deleteSurroundingTextInCodePoints(int beforeLength, int afterLength);
    bool setSelection(int start, int end);
    bool selectAll();
    std::optional<std::u16string> textBeforeCursor(int length);
    std::optional<std::u16string> textAfterCursor(int length);
    std::optional<std::u16string> selectedText();
    // `hintMaxChars` ≤ 0: the whole text.
    std::optional<ExtractedText> extractedText(int hintMaxChars);
    std::optional<ImeState> state();

    // A batch: the input method's changes between the two are told once, at its end.
    void beginBatchEdit() { ++m_batch; }
    void endBatchEdit()
    {
        if (m_batch > 0)
            --m_batch;
    }
    bool inBatch() const { return m_batch > 0; }

    // The state to tell InputMethodManager.updateSelection, once it differs from the last told
    // (and no batch is open); nullopt: nothing new. `forget()` after a restartInput.
    std::optional<ImeState> stateToReport();
    void forget() { m_reported.reset(); }

private:
    InputHandler *handler() const { return m_handler ? m_handler() : nullptr; }
    bool insert(std::u16string_view text, int newCursorPosition, bool composing);
    std::optional<std::u16string> textBeside(int length, bool before);
    void placeCaretAround(Range inserted, int newCursorPosition, InputHandler &h);
    bool deleteAround(Range before, Range after, InputHandler &h);

    std::function<InputHandler *()> m_handler;
    int m_batch = 0;
    std::optional<ImeState> m_reported;
};

// `count` code points before (or after) `offset` in `text`, as a UTF-16 length (a surrogate pair
// counts once; never past the text's ends).
int codeUnitsBefore(std::u16string_view text, int offset, int count);
int codeUnitsAfter(std::u16string_view text, int offset, int count);

} // namespace brulion::atrament::droid
