#include "win32/win32tsf.h"

#include <windows.h>

// (After windows.h, which they need.)
#include <msctf.h>
#include <ole2.h>
#include <textstor.h>

#include <algorithm>
#include <atomic>
#include <string>
#include <utility>

namespace brulion::atrament::win32 {

// --- the pure parts --------------------------------------------------------------------------------

void markComposition(InputHandler &handler, Range range)
{
    const int length = handler.textLength();
    range.start = std::clamp(range.start, 0, length);
    range.end = std::clamp(range.end, range.start, length);
    const auto selection = handler.selection();
    const std::u16string text = handler.textForRange(range);
    // (Re-marked in place: the same text, the caret where it was, relative to the composition.)
    std::optional<Range> caret;
    if (selection) {
        const Range s = selection->range();
        caret = Range{std::clamp(s.start - range.start, 0, range.length()),
                      std::clamp(s.end - range.start, 0, range.length())};
    }
    handler.replaceAndMarkText(range, text, caret);
}

void unmarkComposition(InputHandler &handler)
{
    if (handler.markedRange())
        handler.unmarkText();
}

// --- the text store --------------------------------------------------------------------------------

namespace {

constexpr TsViewCookie kView = 1;

// (COM interfaces have no virtual destructor: the store deletes itself in Release(), as its own
// type, never through one of them — GCC's warning does not apply.)
#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wnon-virtual-dtor"
#endif
class TextStore final : public ITextStoreACP, public ITfContextOwnerCompositionSink {
public:
    explicit TextStore(TsfHost host) : m_host(std::move(host)) { }

    // --- IUnknown
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void **out) override
    {
        if (!out)
            return E_POINTER;
        if (iid == IID_IUnknown || iid == IID_ITextStoreACP)
            *out = static_cast<ITextStoreACP *>(this);
        else if (iid == IID_ITfContextOwnerCompositionSink)
            *out = static_cast<ITfContextOwnerCompositionSink *>(this);
        else {
            *out = nullptr;
            return E_NOINTERFACE;
        }
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return ++m_refs; }
    ULONG STDMETHODCALLTYPE Release() override
    {
        const ULONG left = --m_refs;
        if (left == 0)
            delete this;
        return left;
    }

    // --- the sink and the locks
    HRESULT STDMETHODCALLTYPE AdviseSink(REFIID iid, IUnknown *unknown, DWORD) override
    {
        if (iid != IID_ITextStoreACPSink)
            return E_INVALIDARG;
        ITextStoreACPSink *sink = nullptr;
        if (FAILED(unknown->QueryInterface(IID_ITextStoreACPSink, reinterpret_cast<void **>(&sink))))
            return E_NOINTERFACE;
        if (m_sink)
            m_sink->Release();
        m_sink = sink;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE UnadviseSink(IUnknown *) override
    {
        if (!m_sink)
            return E_UNEXPECTED; // (no sink advised)
        m_sink->Release();
        m_sink = nullptr;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE RequestLock(DWORD flags, HRESULT *session) override
    {
        if (!m_sink || !session)
            return E_UNEXPECTED;
        if (m_lock) {
            // (Inside a lock: a synchronous one cannot be had; an asynchronous one comes after it.)
            if (flags & TS_LF_SYNC) {
                *session = TS_E_SYNCHRONOUS;
                return S_OK;
            }
            m_queued |= flags & TS_LF_READWRITE;
            *session = TS_S_ASYNC;
            return S_OK;
        }
        m_lock = flags & TS_LF_READWRITE;
        *session = m_sink->OnLockGranted(m_lock);
        m_lock = 0;
        while (const DWORD queued = std::exchange(m_queued, 0)) {
            m_lock = queued;
            m_sink->OnLockGranted(queued);
            m_lock = 0;
        }
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetStatus(TS_STATUS *status) override
    {
        status->dwDynamicFlags = 0;
        status->dwStaticFlags = TS_SS_NOHIDDENTEXT;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE QueryInsert(LONG start, LONG end, ULONG, LONG *resultStart, LONG *resultEnd) override
    {
        *resultStart = start;
        *resultEnd = end;
        return S_OK;
    }

    // --- the selection and the text
    HRESULT STDMETHODCALLTYPE GetSelection(ULONG index, ULONG count, TS_SELECTION_ACP *out, ULONG *fetched) override
    {
        *fetched = 0;
        InputHandler *h = readable();
        if (!h)
            return TS_E_NOLOCK;
        if (count == 0 || (index != TS_DEFAULT_SELECTION && index != 0))
            return S_OK;
        const auto s = h->selection().value_or(InputHandler::Selection{h->textLength(), h->textLength()});
        const Range r = s.range();
        out[0] = {r.start, r.end, {s.focus < s.anchor ? TS_AE_START : TS_AE_END, FALSE}};
        *fetched = 1;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE SetSelection(ULONG count, const TS_SELECTION_ACP *selection) override
    {
        InputHandler *h = writable();
        if (!h)
            return TS_E_NOLOCK;
        if (count == 0)
            return E_INVALIDARG;
        const TS_SELECTION_ACP &s = selection[0];
        const bool backwards = s.style.ase == TS_AE_START;
        h->setSelection(backwards ? InputHandler::Selection{int(s.acpEnd), int(s.acpStart)}
                                  : InputHandler::Selection{int(s.acpStart), int(s.acpEnd)});
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetText(LONG start, LONG end, WCHAR *text, ULONG textSize, ULONG *textGot,
                                      TS_RUNINFO *runs, ULONG runsSize, ULONG *runsGot, LONG *next) override
    {
        *textGot = 0;
        *runsGot = 0;
        InputHandler *h = readable();
        if (!h)
            return TS_E_NOLOCK;
        const LONG length = h->textLength();
        if (end == -1)
            end = length;
        if (start < 0 || start > length || end < start || end > length)
            return TF_E_INVALIDPOS;
        const LONG take = std::min<LONG>(end - start, LONG(textSize));
        const std::u16string part = h->textForRange(Range{int(start), int(start + take)});
        std::copy(part.begin(), part.end(), reinterpret_cast<char16_t *>(text));
        *textGot = ULONG(part.size());
        if (runsSize > 0 && runs) {
            runs[0] = {ULONG(part.size()), TS_RT_PLAIN};
            *runsGot = 1;
        }
        *next = start + LONG(part.size());
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE SetText(DWORD, LONG start, LONG end, const WCHAR *text, ULONG size,
                                      TS_TEXTCHANGE *change) override
    {
        InputHandler *h = writable();
        if (!h)
            return TS_E_NOLOCK;
        const LONG length = h->textLength();
        if (start < 0 || start > length || end < start || end > length)
            return TF_E_INVALIDPOS;
        h->replaceText(Range{int(start), int(end)},
                       std::u16string_view(reinterpret_cast<const char16_t *>(text), size));
        *change = {start, end, start + LONG(size)};
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE InsertTextAtSelection(DWORD flags, const WCHAR *text, ULONG size, LONG *start, LONG *end,
                                                    TS_TEXTCHANGE *change) override
    {
        InputHandler *h = (flags & TS_IAS_QUERYONLY) ? readable() : writable();
        if (!h)
            return TS_E_NOLOCK;
        const Range r = h->selection().value_or(InputHandler::Selection{h->textLength(), h->textLength()}).range();
        if (flags & TS_IAS_QUERYONLY) {
            *start = r.start;
            *end = r.end;
            return S_OK;
        }
        h->replaceText(r, std::u16string_view(reinterpret_cast<const char16_t *>(text), size));
        *start = r.start;
        *end = r.start + LONG(size);
        if (change)
            *change = {r.start, r.end, *end};
        return S_OK;
    }

    // --- the layout
    HRESULT STDMETHODCALLTYPE GetEndACP(LONG *end) override
    {
        InputHandler *h = readable();
        if (!h)
            return TS_E_NOLOCK;
        *end = h->textLength();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetActiveView(TsViewCookie *view) override
    {
        *view = kView;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetACPFromPoint(TsViewCookie, const POINT *, DWORD, LONG *) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE GetTextExt(TsViewCookie, LONG start, LONG end, RECT *rect, BOOL *clipped) override
    {
        InputHandler *h = readable();
        if (!h)
            return TS_E_NOLOCK;
        const auto bounds = h->boundsForRange(Range{int(start), int(end)});
        if (!bounds)
            return TS_E_NOLAYOUT;
        *rect = m_host.toScreen(*bounds);
        *clipped = FALSE;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetScreenExt(TsViewCookie, RECT *rect) override
    {
        InputHandler *h = m_host.handler ? m_host.handler() : nullptr;
        const auto bounds = h ? h->inputBounds() : std::nullopt;
        if (bounds)
            *rect = m_host.toScreen(*bounds);
        else if (m_host.hwnd) {
            GetClientRect(m_host.hwnd, rect);
            MapWindowPoints(m_host.hwnd, nullptr, reinterpret_cast<POINT *>(rect), 2);
        } else
            *rect = {};
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetWnd(TsViewCookie, HWND *hwnd) override
    {
        *hwnd = m_host.hwnd;
        return S_OK;
    }

    // --- what a plain text field has none of
    HRESULT STDMETHODCALLTYPE GetFormattedText(LONG, LONG, IDataObject **) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE GetEmbedded(LONG, REFGUID, REFIID, IUnknown **) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE QueryInsertEmbedded(const GUID *, const FORMATETC *, BOOL *insertable) override
    {
        *insertable = FALSE;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE InsertEmbedded(DWORD, LONG, LONG, IDataObject *, TS_TEXTCHANGE *) override
    {
        return E_NOTIMPL;
    }
    HRESULT STDMETHODCALLTYPE InsertEmbeddedAtSelection(DWORD, IDataObject *, LONG *, LONG *, TS_TEXTCHANGE *) override
    {
        return E_NOTIMPL;
    }
    HRESULT STDMETHODCALLTYPE RequestSupportedAttrs(DWORD, ULONG, const TS_ATTRID *) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE RequestAttrsAtPosition(LONG, ULONG, const TS_ATTRID *, DWORD) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE RequestAttrsTransitioningAtPosition(LONG, ULONG, const TS_ATTRID *, DWORD) override
    {
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE FindNextAttrTransition(LONG, LONG, ULONG, const TS_ATTRID *, DWORD, LONG *next,
                                                     BOOL *found, LONG *offset) override
    {
        *next = 0;
        *found = FALSE;
        *offset = 0;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE RetrieveRequestedAttrs(ULONG, TS_ATTRVAL *, ULONG *fetched) override
    {
        *fetched = 0;
        return S_OK;
    }

    // --- ITfContextOwnerCompositionSink: the composition marked in the field
    HRESULT STDMETHODCALLTYPE OnStartComposition(ITfCompositionView *, BOOL *ok) override
    {
        *ok = TRUE;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE OnUpdateComposition(ITfCompositionView *, ITfRange *range) override
    {
        InputHandler *h = m_host.handler ? m_host.handler() : nullptr;
        ITfRangeACP *acp = nullptr;
        if (!h || !range || FAILED(range->QueryInterface(IID_ITfRangeACP, reinterpret_cast<void **>(&acp))))
            return S_OK;
        LONG start = 0, length = 0;
        if (SUCCEEDED(acp->GetExtent(&start, &length)))
            markComposition(*h, Range{int(start), int(start + length)});
        acp->Release();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE OnEndComposition(ITfCompositionView *) override
    {
        if (InputHandler *h = m_host.handler ? m_host.handler() : nullptr)
            unmarkComposition(*h);
        return S_OK;
    }

    // The app changed the field (outside TSF's locks): TSF reads it again.
    void changed()
    {
        InputHandler *h = m_host.handler ? m_host.handler() : nullptr;
        if (!m_sink || m_lock || !h)
            return;
        const LONG length = h->textLength();
        const TS_TEXTCHANGE change{0, m_lastLength, length};
        m_lastLength = length;
        m_sink->OnTextChange(0, &change);
        m_sink->OnSelectionChange();
        m_sink->OnLayoutChange(TS_LC_CHANGE, kView);
    }

private:
    ~TextStore()
    {
        if (m_sink)
            m_sink->Release();
    }
    InputHandler *readable()
    {
        InputHandler *h = m_lock ? (m_host.handler ? m_host.handler() : nullptr) : nullptr;
        if (h)
            m_lastLength = h->textLength();
        return h;
    }
    InputHandler *writable() { return (m_lock & TS_LF_READWRITE) == TS_LF_READWRITE ? readable() : nullptr; }

    TsfHost m_host;
    ITextStoreACPSink *m_sink = nullptr;
    DWORD m_lock = 0;
    DWORD m_queued = 0;
    LONG m_lastLength = 0;
    std::atomic<ULONG> m_refs{1};
};
#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

} // namespace

ITextStoreACP *makeTextStore(TsfHost host)
{
    return new TextStore(std::move(host));
}

void textStoreChanged(ITextStoreACP *store)
{
    if (store)
        static_cast<TextStore *>(store)->changed();
}

// --- the window's document -------------------------------------------------------------------------

TsfDocument::TsfDocument(TsfHost host) : m_hwnd(host.hwnd)
{
    // (TSF needs COM on this thread: initialised here, apartment-threaded, as the UI thread's is.)
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    if (FAILED(CoCreateInstance(CLSID_TF_ThreadMgr, nullptr, CLSCTX_INPROC_SERVER, IID_ITfThreadMgr,
                                reinterpret_cast<void **>(&m_threads))))
        return;
    if (FAILED(m_threads->Activate(&m_client)) || FAILED(m_threads->CreateDocumentMgr(&m_documents))) {
        m_threads->Release();
        m_threads = nullptr;
        return;
    }
    m_store = makeTextStore(std::move(host));
    TfEditCookie cookie = 0;
    if (FAILED(m_documents->CreateContext(m_client, 0, static_cast<ITextStoreACP *>(m_store), &m_context, &cookie))
        || FAILED(m_documents->Push(m_context))) {
        if (m_context)
            m_context->Release();
        m_context = nullptr;
        m_documents->Release();
        m_documents = nullptr;
    }
}

TsfDocument::~TsfDocument()
{
    if (m_threads && m_focused) {
        ITfDocumentMgr *previous = nullptr;
        m_threads->AssociateFocus(m_hwnd, nullptr, &previous);
        if (previous)
            previous->Release();
    }
    if (m_documents) {
        m_documents->Pop(TF_POPF_ALL);
        m_documents->Release();
    }
    if (m_context)
        m_context->Release();
    if (m_store)
        m_store->Release();
    if (m_threads) {
        m_threads->Deactivate();
        m_threads->Release();
    }
    CoUninitialize();
}

void TsfDocument::inputStateChanged(bool takesText)
{
    if (!active())
        return;
    if (takesText != m_focused) {
        ITfDocumentMgr *previous = nullptr;
        m_threads->AssociateFocus(m_hwnd, takesText ? m_documents : nullptr, &previous);
        if (previous)
            previous->Release();
        m_focused = takesText;
    }
    if (takesText)
        textStoreChanged(m_store);
}

} // namespace brulion::atrament::win32
