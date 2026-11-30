#include "win32/win32accessibility.h"

#include "ui/window.h"
#include "win32/win32window_p.h"

#include <windows.h>

// (After windows.h, which they need.)
#include <ole2.h>
#include <uiautomation.h>

#include <algorithm>
#include <atomic>
#include <memory>
#include <string>

namespace brulion::atrament::win32 {

// --- the pure parts ------------------------------------------------------------------------------

long controlTypeOf(Role role)
{
    switch (role) {
    case Role::Window: return UIA_PaneControlTypeId; // (the HWND's own provider is the window)
    case Role::Group: return UIA_GroupControlTypeId;
    case Role::Button: return UIA_ButtonControlTypeId;
    case Role::CheckBox: return UIA_CheckBoxControlTypeId;
    case Role::RadioButton: return UIA_RadioButtonControlTypeId;
    case Role::Switch: return UIA_ButtonControlTypeId; // (Windows' toggle switch: a button that toggles)
    case Role::Link: return UIA_HyperlinkControlTypeId;
    case Role::Text: return UIA_TextControlTypeId;
    case Role::Heading: return UIA_TextControlTypeId; // (with its heading level)
    case Role::TextInput: return UIA_EditControlTypeId;
    case Role::List: return UIA_ListControlTypeId;
    case Role::ListItem: return UIA_ListItemControlTypeId;
    case Role::Image: return UIA_ImageControlTypeId;
    case Role::ScrollView: return UIA_PaneControlTypeId;
    case Role::TabList: return UIA_TabControlTypeId;
    case Role::Tab: return UIA_TabItemControlTypeId;
    case Role::MenuItem: return UIA_MenuItemControlTypeId;
    case Role::Separator: return UIA_SeparatorControlTypeId;
    case Role::ProgressBar: return UIA_ProgressBarControlTypeId;
    case Role::Slider: return UIA_SliderControlTypeId;
    case Role::Dialog: return UIA_WindowControlTypeId;
    case Role::Table: return UIA_TableControlTypeId;
    case Role::Row:
    case Role::Cell: return UIA_DataItemControlTypeId;
    case Role::ColumnHeader: return UIA_HeaderItemControlTypeId;
    case Role::None: break;
    }
    return UIA_CustomControlTypeId;
}

UiaPatterns patternsOf(const AccessibilityNode &node)
{
    UiaPatterns p;
    const bool clicks = node.actions & actionBit(AccessibilityAction::Click);
    p.toggle = node.states.checkable;
    p.invoke = clicks && !p.toggle;
    p.rangeValue = node.hasRange;
    p.value = !p.rangeValue && (node.role == Role::TextInput || !node.value.empty());
    return p;
}

int toggleStateOf(const AccessibilityStates &states)
{
    if (states.mixed)
        return ToggleState_Indeterminate;
    return states.checked ? ToggleState_On : ToggleState_Off;
}

std::array<int, 3> runtimeIdOf(AccessNodeId id)
{
    return {UiaAppendRuntimeId, int(id & 0x7fffffff), int((id >> 31) & 0x7fffffff)};
}

std::u16string automationIdOf(AccessNodeId id)
{
    std::u16string hex;
    for (AccessNodeId v = id; v; v >>= 4)
        hex.insert(hex.begin(), u"0123456789abcdef"[v & 15]);
    return hex.empty() ? u"0" : hex;
}

std::optional<long> headingLevelOf(const AccessibilityNode &node)
{
    if (node.role != Role::Heading || node.level < 1 || node.level > 9)
        return std::nullopt;
    return 80051 + node.level - 1; // HeadingLevel1 …
}

Rect screenBounds(Rect bounds, float scale, Point clientOrigin)
{
    return Rect::fromXYWH(clientOrigin.x + bounds.origin.x * scale, clientOrigin.y + bounds.origin.y * scale,
                          bounds.size.width * scale, bounds.size.height * scale);
}

// --- the providers ---------------------------------------------------------------------------------

namespace {

// (UIA_E_ELEMENTNOTAVAILABLE: the node is gone, or the window.)
constexpr HRESULT kGone = HRESULT(0x80040201L);
// (UIA_HeadingLevelPropertyId, newer than some SDKs' headers.)
constexpr PROPERTYID kHeadingLevelProperty = 30173;

// The window's side, shared by its providers: gone (null window) once the window is.
struct Exposed {
    HWND hwnd = nullptr;
    Win32Window *host = nullptr;
    Window *window = nullptr;

    const AccessibilityTree *tree() const { return window ? &window->accessibilityTree() : nullptr; }
    // A node by id; the root for id 0.
    const AccessibilityNode *find(AccessNodeId id) const
    {
        const AccessibilityTree *t = tree();
        if (!t)
            return nullptr;
        return id ? t->find(id) : t->root();
    }
    Point clientOrigin() const
    {
        POINT p{0, 0};
        ClientToScreen(hwnd, &p);
        return {float(p.x), float(p.y)};
    }
};

// An action of an assistive technology, run by the loop (never inside UIA's call), while the
// window is still the one asked.
void perform(const std::shared_ptr<Exposed> &exposed, AccessNodeId id, AccessibilityActionRequest request,
             std::u16string text = {})
{
    if (!exposed->window)
        return;
    exposed->host->platform().post([exposed, w = exposed->window, id, request, text = std::move(text)]() mutable {
        if (exposed->window != w)
            return;
        request.text = text;
        w->performAccessibilityAction(id, request);
    });
}

BSTR bstr(std::u16string_view s)
{
    return SysAllocStringLen(reinterpret_cast<const OLECHAR *>(s.data()), UINT(s.size()));
}

// (COM interfaces have no virtual destructor: a provider deletes itself in Release(), as its own
// type, never through one of them — GCC's warning does not apply.)
#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wnon-virtual-dtor"
#endif
class Node final : public IRawElementProviderSimple,
                   public IRawElementProviderFragment,
                   public IRawElementProviderFragmentRoot,
                   public IInvokeProvider,
                   public IToggleProvider,
                   public IValueProvider,
                   public IRangeValueProvider {
public:
    // `id` 0: the window's root, whatever node it is in a frame.
    Node(std::shared_ptr<Exposed> exposed, AccessNodeId id) : m_exposed(std::move(exposed)), m_id(id) { }

    static Node *make(const std::shared_ptr<Exposed> &exposed, const AccessibilityNode *node)
    {
        if (!node)
            return nullptr;
        const AccessibilityTree *t = exposed->tree();
        return new Node(exposed, t && node == t->root() ? 0 : node->id);
    }

    // --- IUnknown (one for every interface)
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void **out) override
    {
        if (!out)
            return E_POINTER;
        *out = nullptr;
        if (iid == __uuidof(IUnknown) || iid == __uuidof(IRawElementProviderSimple))
            *out = static_cast<IRawElementProviderSimple *>(this);
        else if (iid == __uuidof(IRawElementProviderFragment))
            *out = static_cast<IRawElementProviderFragment *>(this);
        else if (iid == __uuidof(IRawElementProviderFragmentRoot) && m_id == 0)
            *out = static_cast<IRawElementProviderFragmentRoot *>(this);
        // (The patterns GetPatternProvider gave are asked for as these.)
        else if (iid == __uuidof(IInvokeProvider))
            *out = static_cast<IInvokeProvider *>(this);
        else if (iid == __uuidof(IToggleProvider))
            *out = static_cast<IToggleProvider *>(this);
        else if (iid == __uuidof(IValueProvider))
            *out = static_cast<IValueProvider *>(this);
        else if (iid == __uuidof(IRangeValueProvider))
            *out = static_cast<IRangeValueProvider *>(this);
        else
            return E_NOINTERFACE;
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

    // --- IRawElementProviderSimple
    HRESULT STDMETHODCALLTYPE get_ProviderOptions(ProviderOptions *options) override
    {
        *options = ProviderOptions(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetPatternProvider(PATTERNID pattern, IUnknown **out) override
    {
        *out = nullptr;
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        const UiaPatterns p = patternsOf(*n);
        IUnknown *provider = nullptr;
        if (pattern == UIA_InvokePatternId && p.invoke)
            provider = static_cast<IInvokeProvider *>(this);
        else if (pattern == UIA_TogglePatternId && p.toggle)
            provider = static_cast<IToggleProvider *>(this);
        else if (pattern == UIA_ValuePatternId && p.value)
            provider = static_cast<IValueProvider *>(this);
        else if (pattern == UIA_RangeValuePatternId && p.rangeValue)
            provider = static_cast<IRangeValueProvider *>(this);
        if (provider) {
            AddRef();
            *out = provider;
        }
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetPropertyValue(PROPERTYID property, VARIANT *out) override;
    HRESULT STDMETHODCALLTYPE get_HostRawElementProvider(IRawElementProviderSimple **out) override
    {
        *out = nullptr;
        return m_id == 0 && m_exposed->window ? UiaHostProviderFromHwnd(m_exposed->hwnd, out) : S_OK;
    }

    // --- IRawElementProviderFragment
    HRESULT STDMETHODCALLTYPE Navigate(NavigateDirection direction, IRawElementProviderFragment **out) override;
    HRESULT STDMETHODCALLTYPE GetRuntimeId(SAFEARRAY **out) override
    {
        *out = nullptr;
        if (m_id == 0)
            return S_OK; // (the root's is its HWND's)
        const std::array<int, 3> id = runtimeIdOf(m_id);
        SAFEARRAY *array = SafeArrayCreateVector(VT_I4, 0, LONG(id.size()));
        int *data = nullptr;
        if (array && SUCCEEDED(SafeArrayAccessData(array, reinterpret_cast<void **>(&data)))) {
            std::copy(id.begin(), id.end(), data);
            SafeArrayUnaccessData(array);
        }
        *out = array;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE get_BoundingRectangle(UiaRect *out) override
    {
        *out = {};
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        const Rect r = screenBounds(n->bounds, m_exposed->host->scale(), m_exposed->clientOrigin());
        *out = {r.origin.x, r.origin.y, r.size.width, r.size.height};
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetEmbeddedFragmentRoots(SAFEARRAY **out) override
    {
        *out = nullptr;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE SetFocus() override { return act(AccessibilityAction::Focus); }
    HRESULT STDMETHODCALLTYPE get_FragmentRoot(IRawElementProviderFragmentRoot **out) override
    {
        *out = m_exposed->window ? static_cast<IRawElementProviderFragmentRoot *>(new Node(m_exposed, 0)) : nullptr;
        return *out ? S_OK : kGone;
    }

    // --- IRawElementProviderFragmentRoot
    HRESULT STDMETHODCALLTYPE ElementProviderFromPoint(double x, double y, IRawElementProviderFragment **out) override
    {
        *out = nullptr;
        const AccessibilityTree *t = m_exposed->tree();
        if (!t)
            return kGone;
        const Point origin = m_exposed->clientOrigin();
        const float scale = m_exposed->host->scale();
        const Point p{float((x - origin.x) / scale), float((y - origin.y) / scale)};
        *out = fragment(t->hitTest(p));
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetFocus(IRawElementProviderFragment **out) override
    {
        *out = nullptr;
        const AccessibilityTree *t = m_exposed->tree();
        if (!t)
            return kGone;
        const AccessibilityNode *focused = t->focused();
        *out = focused != t->root() ? fragment(focused) : nullptr; // (the window's own: none)
        return S_OK;
    }

    // --- IInvokeProvider, IToggleProvider
    HRESULT STDMETHODCALLTYPE Invoke() override { return act(AccessibilityAction::Click); }
    HRESULT STDMETHODCALLTYPE Toggle() override { return act(AccessibilityAction::Click); }
    HRESULT STDMETHODCALLTYPE get_ToggleState(ToggleState *out) override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        *out = ToggleState(toggleStateOf(n->states));
        return S_OK;
    }

    // --- IValueProvider
    HRESULT STDMETHODCALLTYPE SetValue(LPCWSTR value) override
    {
        const std::u16string text = value ? std::u16string(reinterpret_cast<const char16_t *>(value)) : u"";
        return act(AccessibilityAction::SetValue, text);
    }
    HRESULT STDMETHODCALLTYPE get_Value(BSTR *out) override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        *out = bstr(n->value);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE get_IsReadOnly(BOOL *out) override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        // (A read-only field still names SetValue, and refuses it: not editable.)
        *out = !(n->actions & actionBit(AccessibilityAction::SetValue)) || n->states.disabled
               || (n->role == Role::TextInput && !n->states.editable);
        return S_OK;
    }

    // --- IRangeValueProvider
    HRESULT STDMETHODCALLTYPE SetValue(double value) override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        AccessibilityActionRequest request{AccessibilityAction::SetValue, {}, {}, float(value), {}};
        perform(m_exposed, n->id, request);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE get_Value(double *out) override { return range(out, &AccessibilityRange::value); }
    HRESULT STDMETHODCALLTYPE get_Maximum(double *out) override { return range(out, &AccessibilityRange::max); }
    HRESULT STDMETHODCALLTYPE get_Minimum(double *out) override { return range(out, &AccessibilityRange::min); }
    HRESULT STDMETHODCALLTYPE get_LargeChange(double *out) override
    {
        const HRESULT r = range(out, &AccessibilityRange::step);
        *out *= 10;
        return r;
    }
    HRESULT STDMETHODCALLTYPE get_SmallChange(double *out) override { return range(out, &AccessibilityRange::step); }

private:
    ~Node() = default;
    const AccessibilityNode *node() const { return m_exposed->find(m_id); }
    IRawElementProviderFragment *fragment(const AccessibilityNode *n) const
    {
        Node *made = make(m_exposed, n);
        return made ? static_cast<IRawElementProviderFragment *>(made) : nullptr;
    }
    HRESULT act(AccessibilityAction action, std::u16string text = {})
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        if (!(n->actions & actionBit(action)))
            return UIA_E_INVALIDOPERATION;
        AccessibilityActionRequest request;
        request.action = action;
        perform(m_exposed, n->id, request, std::move(text));
        return S_OK;
    }
    HRESULT range(double *out, float AccessibilityRange::*field) const
    {
        *out = 0;
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        *out = double(n->range.*field);
        return S_OK;
    }

    std::shared_ptr<Exposed> m_exposed;
    AccessNodeId m_id;
    std::atomic<ULONG> m_refs{1};
};
#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

HRESULT Node::GetPropertyValue(PROPERTYID property, VARIANT *out)
{
    VariantInit(out);
    const AccessibilityNode *n = node();
    if (!n)
        return kGone;
    const auto flag = [out](bool on) {
        out->vt = VT_BOOL;
        out->boolVal = on ? VARIANT_TRUE : VARIANT_FALSE;
    };
    const auto text = [out](std::u16string_view s) {
        out->vt = VT_BSTR;
        out->bstrVal = bstr(s);
    };
    switch (property) {
    case UIA_ControlTypePropertyId:
        out->vt = VT_I4;
        out->lVal = controlTypeOf(n->role);
        break;
    case UIA_NamePropertyId: text(n->name); break;
    case UIA_HelpTextPropertyId:
        if (!n->description.empty())
            text(n->description);
        break;
    case UIA_AutomationIdPropertyId: text(automationIdOf(n->id)); break;
    case UIA_FrameworkIdPropertyId: text(u"Atrament"); break;
    case UIA_IsKeyboardFocusablePropertyId: flag(n->states.focusable); break;
    case UIA_HasKeyboardFocusPropertyId: flag(n->states.focused); break;
    case UIA_IsEnabledPropertyId: flag(!n->states.disabled); break;
    case UIA_IsOffscreenPropertyId: flag(n->states.offscreen); break;
    case UIA_IsPasswordPropertyId: flag(n->states.password); break;
    case UIA_IsControlElementPropertyId:
    case UIA_IsContentElementPropertyId: flag(true); break;
    case kHeadingLevelProperty:
        if (const auto level = headingLevelOf(*n)) {
            out->vt = VT_I4;
            out->lVal = *level;
        }
        break;
    default: break;
    }
    return S_OK;
}

HRESULT Node::Navigate(NavigateDirection direction, IRawElementProviderFragment **out)
{
    *out = nullptr;
    const AccessibilityTree *t = m_exposed->tree();
    const AccessibilityNode *n = node();
    if (!t || !n)
        return kGone;
    const AccessibilityNode *to = nullptr;
    const AccessibilityNode *parent = t->parentOf(*n);
    switch (direction) {
    case NavigateDirection_Parent: to = parent; break;
    case NavigateDirection_NextSibling: to = parent ? t->child(*parent, n->indexInParent + 1) : nullptr; break;
    // (child() is null outside the children.)
    case NavigateDirection_PreviousSibling: to = parent ? t->child(*parent, n->indexInParent - 1) : nullptr; break;
    case NavigateDirection_FirstChild: to = t->child(*n, 0); break;
    case NavigateDirection_LastChild: to = t->child(*n, n->childCount - 1); break;
    }
    *out = fragment(to);
    return S_OK;
}

// --- the bridge ------------------------------------------------------------------------------------

class Bridge final : public UiaBridge {
public:
    explicit Bridge(std::shared_ptr<Exposed> exposed) : m_exposed(std::move(exposed)) { }

    std::optional<LRESULT> getObject(WPARAM wParam, LPARAM lParam) override
    {
        if (LONG(lParam) != LONG(UiaRootObjectId) || !m_exposed->window)
            return std::nullopt;
        auto *provider = static_cast<IRawElementProviderSimple *>(root());
        const LRESULT answer = UiaReturnRawElementProvider(m_exposed->hwnd, wParam, lParam, provider);
        provider->Release();
        return answer;
    }

    void *root() override
    {
        if (m_exposed->window && !m_exposed->window->accessibilityEnabled())
            m_exposed->window->setAccessibilityEnabled(true);
        return static_cast<IRawElementProviderSimple *>(new Node(m_exposed, 0));
    }

    void changed(const std::vector<AccessibilityEvent> &events) override
    {
        if (!UiaClientsAreListening())
            return;
        for (const AccessibilityEvent &e : events)
            raise(e);
    }

    void detach() override
    {
        UiaReturnRawElementProvider(m_exposed->hwnd, 0, 0, nullptr);
        m_exposed->window = nullptr;
    }

private:
    void raise(const AccessibilityEvent &e)
    {
        const AccessibilityTree *t = m_exposed->tree();
        const AccessibilityNode *n = t ? (e.node ? t->find(e.node) : nullptr) : nullptr;
        using Type = AccessibilityEvent::Type;
        switch (e.type) {
        case Type::Focus:
            if (n)
                withProvider(n, [](IRawElementProviderSimple *p) {
                    UiaRaiseAutomationEvent(p, UIA_AutomationFocusChangedEventId);
                });
            break;
        case Type::NameChanged:
            if (n)
                property(n, UIA_NamePropertyId, n->name);
            break;
        case Type::ValueChanged:
            if (n)
                property(n, UIA_ValueValuePropertyId, n->value);
            break;
        case Type::StateChanged:
            if (n && (e.changed.checked || e.changed.mixed))
                withProvider(n, [n](IRawElementProviderSimple *p) {
                    VARIANT before, after;
                    VariantInit(&before);
                    VariantInit(&after);
                    after.vt = VT_I4;
                    after.lVal = toggleStateOf(n->states);
                    UiaRaiseAutomationPropertyChangedEvent(p, UIA_ToggleToggleStatePropertyId, before, after);
                });
            break;
        case Type::Added:
        case Type::Removed:
        case Type::ChildrenChanged:
        case Type::TreeReset: {
            // (The children of the node whose children changed — or the root's — read again.)
            const AccessibilityNode *parent =
                    e.type == Type::ChildrenChanged ? n : (t && e.parent ? t->find(e.parent) : nullptr);
            if (!parent && t)
                parent = t->root();
            if (parent)
                withProvider(parent, [](IRawElementProviderSimple *p) {
                    UiaRaiseStructureChangedEvent(p, StructureChangeType_ChildrenInvalidated, nullptr, 0);
                });
            break;
        }
        default: break;
        }
    }

    template<typename F>
    void withProvider(const AccessibilityNode *n, F &&f)
    {
        Node *node = Node::make(m_exposed, n);
        if (!node)
            return;
        f(static_cast<IRawElementProviderSimple *>(node));
        static_cast<IRawElementProviderSimple *>(node)->Release();
    }

    void property(const AccessibilityNode *n, PROPERTYID id, std::u16string_view value)
    {
        withProvider(n, [id, value](IRawElementProviderSimple *p) {
            VARIANT before, after;
            VariantInit(&before);
            VariantInit(&after);
            after.vt = VT_BSTR;
            after.bstrVal = bstr(value);
            UiaRaiseAutomationPropertyChangedEvent(p, id, before, after);
            VariantClear(&after);
        });
    }

    std::shared_ptr<Exposed> m_exposed;
};

} // namespace

IRawElementProviderSimple *uiaRootProvider(PlatformWindow &host)
{
    auto *w = dynamic_cast<Win32Window *>(&host);
    UiaBridge *bridge = w ? w->uiaBridge() : nullptr;
    return bridge ? static_cast<IRawElementProviderSimple *>(bridge->root()) : nullptr;
}

void exposeToUiAutomation(PlatformWindow &host, Window &window)
{
    auto *w = dynamic_cast<Win32Window *>(&host);
    if (!w)
        return;
    auto exposed = std::make_shared<Exposed>();
    exposed->hwnd = w->hwnd();
    exposed->host = w;
    exposed->window = &window;
    w->setUiaBridge(std::make_unique<Bridge>(std::move(exposed)));
}

} // namespace brulion::atrament::win32
