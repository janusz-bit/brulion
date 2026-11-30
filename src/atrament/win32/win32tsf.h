#pragma once
// The Text Services Framework (docs/ATRAMENT.md "M4, Win32"): the focused field's text as a TSF
// text store (ITextStoreACP over the element's InputHandler, D10), so the input methods built on
// TSF — Windows' own Japanese, Chinese and Korean IMEs, the touch keyboard's suggestions, dictation,
// reconversion — read the text around the caret and edit it directly, their composition marked in
// the field. IMM32 (win32input.h applyComposition) stays for the input methods that use it.
#include "base/geometry.h"
#include "ui/platform.h"

#include <windows.h>

#include <functional>
#include <optional>

struct ITextStoreACP;
struct ITfThreadMgr;
struct ITfDocumentMgr;
struct ITfContext;

namespace brulion::atrament::win32 {

// What a text store needs of its window.
struct TsfHost {
    HWND hwnd = nullptr;
    // The focused element's handler (null: no field takes text).
    std::function<InputHandler *()> handler;
    // A rectangle of the window (logical px) on the screen (device px).
    std::function<RECT(Rect)> toScreen;
};

// A text store over `host` (its reference count 1: the caller releases it).
ITextStoreACP *makeTextStore(TsfHost host);
// The field's text, selection or layout changed (not by TSF itself): its sink is told.
void textStoreChanged(ITextStoreACP *store);

// A window's TSF document: the thread's manager activated, a document manager with one context
// over a text store, focused with the window while a field takes text. Inactive (and harmless)
// where TSF cannot be had.
class TsfDocument {
public:
    explicit TsfDocument(TsfHost host);
    ~TsfDocument();
    TsfDocument(const TsfDocument &) = delete;
    TsfDocument &operator=(const TsfDocument &) = delete;

    bool active() const { return m_documents != nullptr; }
    // The focused element changed or its text, selection or caret did.
    void inputStateChanged(bool takesText);

private:
    HWND m_hwnd = nullptr;
    ITfThreadMgr *m_threads = nullptr;
    unsigned long m_client = 0;
    ITfDocumentMgr *m_documents = nullptr;
    ITfContext *m_context = nullptr;
    ITextStoreACP *m_store = nullptr;
    bool m_focused = false;
};

// --- the pure parts (tested without TSF)

// TSF's composition covers `range`: it is the field's marked text, the caret left where it is.
void markComposition(InputHandler &handler, Range range);
// TSF's composition ended: its text stays, unmarked (TSF already put the result in place).
void unmarkComposition(InputHandler &handler);

} // namespace brulion::atrament::win32
