#include "win32/win32dragdrop.h"

#include "win32/win32input.h"

#include <windows.h>

// (After windows.h, which they need.)
#include <ole2.h>
#include <shellapi.h>
#include <shlobj.h>

#include <algorithm>
#include <atomic>
#include <cstring>
#include <string>
#include <vector>

namespace brulion::atrament::win32 {

// --- the pure parts --------------------------------------------------------------------------------

DropActions actionsOfEffect(std::uint32_t effect)
{
    DropActions a = 0;
    if (effect & DROPEFFECT_COPY)
        a |= DropActions(DropAction::Copy);
    if (effect & DROPEFFECT_MOVE)
        a |= DropActions(DropAction::Move);
    if (effect & DROPEFFECT_LINK)
        a |= DropActions(DropAction::Link);
    return a;
}

std::uint32_t effectOf(DropAction action)
{
    switch (action) {
    case DropAction::Copy: return DROPEFFECT_COPY;
    case DropAction::Move: return DROPEFFECT_MOVE;
    case DropAction::Link: return DROPEFFECT_LINK;
    case DropAction::None: break;
    }
    return DROPEFFECT_NONE;
}

std::uint32_t effectFor(DropAction chosen, std::uint32_t allowed)
{
    return effectOf(chosen) & allowed;
}

std::string utf8Of(std::u16string_view text)
{
    if (text.empty())
        return {};
    const auto *wide = reinterpret_cast<const wchar_t *>(text.data());
    const int bytes = WideCharToMultiByte(CP_UTF8, 0, wide, int(text.size()), nullptr, 0, nullptr, nullptr);
    std::string out(std::size_t(std::max(bytes, 0)), '\0');
    WideCharToMultiByte(CP_UTF8, 0, wide, int(text.size()), out.data(), bytes, nullptr, nullptr);
    return out;
}

std::u16string utf16Of(std::string_view text)
{
    if (text.empty())
        return {};
    const int units = MultiByteToWideChar(CP_UTF8, 0, text.data(), int(text.size()), nullptr, 0);
    std::u16string out(std::size_t(std::max(units, 0)), u'\0');
    MultiByteToWideChar(CP_UTF8, 0, text.data(), int(text.size()), reinterpret_cast<wchar_t *>(out.data()), units);
    return out;
}

// --- the data object ---------------------------------------------------------------------------------

namespace {

// (COM interfaces have no virtual destructor: the objects delete themselves in Release(), as their
// own types — GCC's warning does not apply.)
#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wnon-virtual-dtor"
#endif

template<typename Interface>
class ComObject : public Interface {
public:
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void **out) override
    {
        if (!out)
            return E_POINTER;
        if (iid == IID_IUnknown || iid == __uuidof(Interface)) {
            *out = static_cast<Interface *>(this);
            this->AddRef();
            return S_OK;
        }
        *out = nullptr;
        return E_NOINTERFACE;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return ++m_refs; }
    ULONG STDMETHODCALLTYPE Release() override
    {
        const ULONG left = --m_refs;
        if (left == 0)
            delete this;
        return left;
    }

protected:
    virtual ~ComObject() = default;

private:
    std::atomic<ULONG> m_refs{1};
};

// A global memory block holding `bytes` (moveable, as the clipboard and OLE want).
HGLOBAL globalOf(const void *bytes, std::size_t size)
{
    HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, size);
    if (!memory)
        return nullptr;
    std::memcpy(GlobalLock(memory), bytes, size);
    GlobalUnlock(memory);
    return memory;
}

class DataObject final : public ComObject<IDataObject> {
public:
    explicit DataObject(const DragData &data)
    {
        for (const auto &[mime, text] : data.texts)
            if (mime == "text/plain" || mime.rfind("text/plain;", 0) == 0) {
                m_text = text;
                m_hasText = true;
            }
        m_files = data.files;
    }

    HRESULT STDMETHODCALLTYPE GetData(FORMATETC *format, STGMEDIUM *medium) override
    {
        if (QueryGetData(format) != S_OK)
            return DV_E_FORMATETC;
        medium->tymed = TYMED_HGLOBAL;
        medium->pUnkForRelease = nullptr;
        medium->hGlobal = format->cfFormat == CF_UNICODETEXT ? textMemory() : filesMemory();
        return medium->hGlobal ? S_OK : E_OUTOFMEMORY;
    }
    HRESULT STDMETHODCALLTYPE GetDataHere(FORMATETC *, STGMEDIUM *) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE QueryGetData(FORMATETC *format) override
    {
        if (!format || !(format->tymed & TYMED_HGLOBAL) || format->dwAspect != DVASPECT_CONTENT)
            return DV_E_FORMATETC;
        if ((format->cfFormat == CF_UNICODETEXT && m_hasText) || (format->cfFormat == CF_HDROP && !m_files.empty()))
            return S_OK;
        return DV_E_FORMATETC;
    }
    HRESULT STDMETHODCALLTYPE GetCanonicalFormatEtc(FORMATETC *, FORMATETC *out) override
    {
        out->ptd = nullptr;
        return E_NOTIMPL;
    }
    HRESULT STDMETHODCALLTYPE SetData(FORMATETC *, STGMEDIUM *, BOOL) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE EnumFormatEtc(DWORD direction, IEnumFORMATETC **out) override
    {
        *out = nullptr;
        if (direction != DATADIR_GET)
            return E_NOTIMPL;
        std::vector<FORMATETC> formats;
        if (m_hasText)
            formats.push_back({CF_UNICODETEXT, nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL});
        if (!m_files.empty())
            formats.push_back({CF_HDROP, nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL});
        return SHCreateStdEnumFmtEtc(UINT(formats.size()), formats.data(), out);
    }
    HRESULT STDMETHODCALLTYPE DAdvise(FORMATETC *, DWORD, IAdviseSink *, DWORD *) override
    {
        return OLE_E_ADVISENOTSUPPORTED;
    }
    HRESULT STDMETHODCALLTYPE DUnadvise(DWORD) override { return OLE_E_ADVISENOTSUPPORTED; }
    HRESULT STDMETHODCALLTYPE EnumDAdvise(IEnumSTATDATA **) override { return OLE_E_ADVISENOTSUPPORTED; }

private:
    HGLOBAL textMemory() const { return globalOf(m_text.c_str(), (m_text.size() + 1) * sizeof(char16_t)); }
    // DROPFILES and the paths, each NUL-ended, the list ended by another NUL (wide).
    HGLOBAL filesMemory() const
    {
        std::u16string list;
        for (const std::string &file : m_files) {
            list += utf16Of(file);
            list += u'\0';
        }
        list += u'\0';
        std::vector<char> bytes(sizeof(DROPFILES) + list.size() * sizeof(char16_t));
        DROPFILES header{};
        header.pFiles = sizeof(DROPFILES);
        header.fWide = TRUE;
        std::memcpy(bytes.data(), &header, sizeof header);
        std::memcpy(bytes.data() + sizeof header, list.data(), list.size() * sizeof(char16_t));
        return globalOf(bytes.data(), bytes.size());
    }

    std::u16string m_text;
    bool m_hasText = false;
    std::vector<std::string> m_files;
};

bool offers(IDataObject *object, CLIPFORMAT format)
{
    FORMATETC f{format, nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
    return object && object->QueryGetData(&f) == S_OK;
}

} // namespace

IDataObject *makeDataObject(const DragData &data)
{
    return new DataObject(data);
}

DragOffer offerOf(IDataObject *object, std::uint32_t allowedEffect)
{
    DragOffer offer;
    if (offers(object, CF_UNICODETEXT))
        offer.mimeTypes.push_back("text/plain");
    if (offers(object, CF_HDROP))
        offer.mimeTypes.push_back("text/uri-list");
    offer.allowed = actionsOfEffect(allowedEffect);
    return offer;
}

DragData dataOf(IDataObject *object)
{
    DragData data;
    if (!object)
        return data;
    FORMATETC text{CF_UNICODETEXT, nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
    STGMEDIUM medium{};
    if (object->GetData(&text, &medium) == S_OK) {
        if (const auto *chars = static_cast<const char16_t *>(GlobalLock(medium.hGlobal))) {
            const std::size_t most = GlobalSize(medium.hGlobal) / sizeof(char16_t);
            data.texts.push_back({"text/plain", std::u16string(chars, std::find(chars, chars + most, u'\0'))});
            GlobalUnlock(medium.hGlobal);
        }
        ReleaseStgMedium(&medium);
    }
    FORMATETC files{CF_HDROP, nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
    if (object->GetData(&files, &medium) == S_OK) {
        if (auto drop = static_cast<HDROP>(GlobalLock(medium.hGlobal))) {
            const UINT count = DragQueryFileW(drop, 0xFFFFFFFF, nullptr, 0);
            for (UINT i = 0; i < count; ++i) {
                std::u16string path(DragQueryFileW(drop, i, nullptr, 0), u'\0');
                DragQueryFileW(drop, i, reinterpret_cast<wchar_t *>(path.data()), UINT(path.size() + 1));
                data.files.push_back(utf8Of(path));
            }
            GlobalUnlock(medium.hGlobal);
        }
        ReleaseStgMedium(&medium);
    }
    return data;
}

// --- the drop target ---------------------------------------------------------------------------------

namespace {

class DropTarget final : public ComObject<IDropTarget> {
public:
    explicit DropTarget(DropTargetHost host) : m_host(std::move(host)) { }

    HRESULT STDMETHODCALLTYPE DragEnter(IDataObject *object, DWORD, POINTL at, DWORD *effect) override
    {
        m_allowed = *effect;
        const auto &cb = m_host.callbacks();
        // (The entering's choice until a move makes another: a drop may come before any move.)
        m_chosen = cb.dragEntered ? cb.dragEntered(point(at), offerOf(object, *effect)) : DropAction::None;
        *effect = effectFor(m_chosen, m_allowed);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE DragOver(DWORD, POINTL at, DWORD *effect) override
    {
        m_allowed = *effect;
        const auto &cb = m_host.callbacks();
        m_chosen = cb.dragMoved ? cb.dragMoved(point(at)) : DropAction::None;
        *effect = effectFor(m_chosen, m_allowed);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE DragLeave() override
    {
        const auto &cb = m_host.callbacks();
        if (cb.dragLeft)
            cb.dragLeft();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE Drop(IDataObject *object, DWORD, POINTL at, DWORD *effect) override
    {
        const auto &cb = m_host.callbacks();
        // (The action the last move chose, where the source allows it.)
        const DWORD chosen = effectFor(m_chosen, *effect);
        const DropAction action = chosen ? m_chosen : DropAction::None;
        const bool taken = action != DropAction::None && cb.dropped && cb.dropped(point(at), dataOf(object), action);
        if (!taken && cb.dragLeft && action == DropAction::None)
            cb.dragLeft();
        *effect = taken ? chosen : DROPEFFECT_NONE;
        return S_OK;
    }

private:
    Point point(POINTL at) const
    {
        POINT p{at.x, at.y};
        ScreenToClient(m_host.hwnd, &p);
        return logicalPoint(p.x, p.y, m_host.scale());
    }

    DropTargetHost m_host;
    DWORD m_allowed = DROPEFFECT_NONE;
    DropAction m_chosen = DropAction::None;
};

class DropSource final : public ComObject<IDropSource> {
public:
    HRESULT STDMETHODCALLTYPE QueryContinueDrag(BOOL escape, DWORD keys) override
    {
        if (escape)
            return DRAGDROP_S_CANCEL;
        return (keys & (MK_LBUTTON | MK_RBUTTON)) ? S_OK : DRAGDROP_S_DROP;
    }
    HRESULT STDMETHODCALLTYPE GiveFeedback(DWORD) override { return DRAGDROP_S_USEDEFAULTCURSORS; }
};

#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

} // namespace

IDropTarget *makeDropTarget(DropTargetHost host)
{
    return new DropTarget(std::move(host));
}

std::uint32_t dragOut(const DragData &data, DropActions allowed)
{
    IDataObject *object = makeDataObject(data);
    IDropSource *source = new DropSource();
    DWORD allowedEffect = 0;
    for (const DropAction a : {DropAction::Copy, DropAction::Move, DropAction::Link})
        if (allowed & DropActions(a))
            allowedEffect |= effectOf(a);
    DWORD effect = DROPEFFECT_NONE;
    const HRESULT result = DoDragDrop(object, source, allowedEffect, &effect);
    source->Release();
    object->Release();
    return result == DRAGDROP_S_DROP ? effect : DROPEFFECT_NONE;
}

} // namespace brulion::atrament::win32
