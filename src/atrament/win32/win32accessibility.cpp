#include "win32/win32accessibility.h"

#include "text/segmentation.h"
#include "text/textlayout.h"
#include "text/textsystem.h"
#include "ui/window.h"
#include "win32/win32window_p.h"

#include <windows.h>

// (After windows.h, which they need.)
#include <ole2.h>
#include <uiautomation.h>

#include <algorithm>
#include <atomic>
#include <cmath>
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

namespace {

/// Is `text` a number alone ("30", "-2.5": a slider's words that say nothing more)?
bool isNumber(std::u16string_view text)
{
    return !text.empty() && std::all_of(text.begin(), text.end(), [](char16_t c) {
        return (c >= u'0' && c <= u'9') || c == u'.' || c == u'-' || c == u'+' || c == u',';
    });
}

} // namespace

UiaPatterns patternsOf(const AccessibilityNode &node)
{
    UiaPatterns p;
    const bool clicks = node.actions & actionBit(AccessibilityAction::Click);
    p.toggle = node.states.checkable;
    p.invoke = clicks && !p.toggle;
    p.rangeValue = node.hasRange;
    // (A slider whose words are not its number — "100 %" — gives them through Value too.)
    p.value = (!p.rangeValue && (node.role == Role::TextInput || !node.value.empty()))
              || (p.rangeValue && !node.valueText.empty() && !isNumber(node.valueText));
    p.text = node.role == Role::TextInput || node.role == Role::Text;
    p.expandCollapse = node.states.expandable;
    p.selectionItem = node.states.selectable;
    p.scroll = node.scrolls;
    return p;
}

int expandCollapseStateOf(const AccessibilityStates &states)
{
    return states.expanded ? ExpandCollapseState_Expanded : ExpandCollapseState_Collapsed;
}

ScrollAxis scrollAxisOf(const AccessibilityNode &node, bool horizontal)
{
    const bool along = node.scrolls && (horizontal ? node.scrollX : node.scrollY);
    const float content = horizontal ? node.scrollContent.width : node.scrollContent.height;
    const float shown = horizontal ? node.scrollViewport.width() : node.scrollViewport.height();
    if (!along || content <= shown)
        return {};
    const float offset = horizontal ? node.scrollOffset.x : node.scrollOffset.y;
    return {true, std::clamp(double(offset) / double(content - shown) * 100, 0.0, 100.0),
            double(shown) / double(content) * 100};
}

Point scrollOffsetFor(const AccessibilityNode &node, double horizontalPercent, double verticalPercent)
{
    const auto axis = [](double percent, float now, float content, float shown) {
        if (percent == kNoScroll)
            return now;
        return float(std::clamp(percent, 0.0, 100.0) / 100 * std::max(0.0f, content - shown));
    };
    return {axis(horizontalPercent, node.scrollOffset.x, node.scrollContent.width, node.scrollViewport.width()),
            axis(verticalPercent, node.scrollOffset.y, node.scrollContent.height, node.scrollViewport.height())};
}

float scrollStep(int amount, float viewport)
{
    switch (amount) {
    case ScrollAmount_LargeIncrement: return viewport;
    case ScrollAmount_LargeDecrement: return -viewport;
    case ScrollAmount_SmallIncrement: return viewport / 10;
    case ScrollAmount_SmallDecrement: return -viewport / 10;
    default: return 0;
    }
}

std::u16string_view shownText(const AccessibilityNode &node)
{
    if (node.role == Role::Text)
        return node.name;
    return node.role == Role::TextInput ? node.value : std::u16string_view();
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

std::vector<int> unitBoundaries(const TextUnits &units, TextUnitKind kind)
{
    const std::u16string_view text = units.text;
    const int length = int(text.size());
    std::vector<int> b{0};
    switch (kind) {
    case TextUnitKind::Character:
        for (int i = 0; i < length;)
            b.push_back(i = std::max(i + 1, nextGraphemeBoundary(text, i)));
        break;
    case TextUnitKind::Word:
        for (int i = 0; i < length;)
            b.push_back(i = std::max(i + 1, wordAt(text, i).end));
        break;
    case TextUnitKind::Format: b.insert(b.end(), units.formatStarts.begin(), units.formatStarts.end()); break;
    case TextUnitKind::Line: b.insert(b.end(), units.lineStarts.begin(), units.lineStarts.end()); break;
    case TextUnitKind::Paragraph:
        for (int i = 0; i < length; ++i)
            if (text[std::size_t(i)] == u'\n')
                b.push_back(i + 1);
        break;
    case TextUnitKind::Document: break;
    }
    b.push_back(length);
    std::erase_if(b, [length](int o) { return o < 0 || o > length; });
    std::sort(b.begin(), b.end());
    b.erase(std::unique(b.begin(), b.end()), b.end());
    return b;
}

namespace {

// The index of the unit containing `offset` among the boundaries (the last unit at the end).
std::size_t unitIndex(const std::vector<int> &b, int offset)
{
    const auto after = std::upper_bound(b.begin(), b.end(), offset);
    const std::size_t i = after == b.begin() ? 0 : std::size_t(after - b.begin()) - 1;
    return std::min(i, b.size() >= 2 ? b.size() - 2 : 0);
}

} // namespace

Range unitAt(const TextUnits &units, int offset, TextUnitKind kind)
{
    const std::vector<int> b = unitBoundaries(units, kind);
    if (b.size() < 2)
        return {0, 0};
    const std::size_t i = unitIndex(b, offset);
    return {b[i], b[i + 1]};
}

int moveByUnits(const TextUnits &units, int offset, TextUnitKind kind, int count, int &moved)
{
    const std::vector<int> b = unitBoundaries(units, kind);
    // (From the boundary at or before `offset`: the text's end is one too, so a step back from it
    // reaches the last unit's start.)
    const auto after = std::upper_bound(b.begin(), b.end(), offset);
    const long from = after == b.begin() ? 0 : long(after - b.begin()) - 1;
    const long to = std::clamp(from + count, 0L, long(b.size()) - 1);
    moved = int(to - from);
    return b[std::size_t(to)];
}

long liveSettingOf(Live live)
{
    switch (live) {
    case Live::Polite: return Polite;
    case Live::Assertive: return Assertive;
    case Live::Off: break;
    }
    return Off;
}

std::u16string_view valueOf(const AccessibilityNode &node)
{
    return node.hasRange && !node.valueText.empty() ? node.valueText : node.value;
}

namespace {

UiaEventCall propertyCall(int id, UiaAttributeValue value)
{
    return {UiaEventCall::Kind::Property, id, std::move(value)};
}

UiaEventCall eventCall(int id)
{
    return {UiaEventCall::Kind::Event, id, {}};
}

void stateCalls(const AccessibilityStates &changed, const AccessibilityNode &n, std::vector<UiaEventCall> &calls)
{
    if (changed.expanded)
        calls.push_back(
                propertyCall(UIA_ExpandCollapseExpandCollapseStatePropertyId, long(expandCollapseStateOf(n.states))));
    if (changed.selected && n.states.selected)
        calls.push_back(eventCall(UIA_SelectionItem_ElementSelectedEventId));
    if (changed.checked || changed.mixed)
        calls.push_back(propertyCall(UIA_ToggleToggleStatePropertyId, long(toggleStateOf(n.states))));
    if (changed.disabled)
        calls.push_back(propertyCall(UIA_IsEnabledPropertyId, !n.states.disabled));
}

} // namespace

std::vector<UiaEventCall> uiaEventsFor(const AccessibilityEvent &event, const AccessibilityNode &n)
{
    using Type = AccessibilityEvent::Type;
    std::vector<UiaEventCall> calls;
    switch (event.type) {
    case Type::Focus: calls.push_back(eventCall(UIA_AutomationFocusChangedEventId)); break;
    case Type::NameChanged: calls.push_back(propertyCall(UIA_NamePropertyId, std::u16string(n.name))); break;
    case Type::DescriptionChanged:
        calls.push_back(propertyCall(UIA_HelpTextPropertyId, std::u16string(n.description)));
        break;
    case Type::RoleChanged: calls.push_back(propertyCall(UIA_ControlTypePropertyId, controlTypeOf(n.role))); break;
    case Type::ValueChanged:
        calls.push_back(propertyCall(UIA_ValueValuePropertyId, std::u16string(valueOf(n))));
        if (n.role == Role::TextInput)
            calls.push_back(eventCall(UIA_Text_TextChangedEventId));
        break;
    // (The reader's caret follows the field's.)
    case Type::SelectionChanged: calls.push_back(eventCall(UIA_Text_TextSelectionChangedEventId)); break;
    case Type::StateChanged: stateCalls(event.changed, n, calls); break;
    case Type::ScrollChanged:
        calls.push_back(propertyCall(UIA_ScrollHorizontalScrollPercentPropertyId, scrollAxisOf(n, true).percent));
        calls.push_back(propertyCall(UIA_ScrollVerticalScrollPercentPropertyId, scrollAxisOf(n, false).percent));
        break;
    // A live region said something else: Narrator reads it again, as its LiveSetting asks.
    case Type::LiveChanged: calls.push_back(eventCall(UIA_LiveRegionChangedEventId)); break;
    // Another pane (a view that replaces the content): said once, as the newest.
    case Type::PaneChanged: calls.push_back({UiaEventCall::Kind::Notification, 0, std::u16string(n.paneTitle)}); break;
    default: break;
    }
    return calls;
}

std::vector<TextAttributes> attributeRuns(const AccessibilityNode &node, const FontCollection &fonts)
{
    std::vector<TextAttributes> runs;
    const int length = node.textLayout ? node.textLayout->length() : 0;
    for (int at = 0; at < length;) {
        runs.push_back(textAttributesAt(node, fonts, at));
        at = std::max(at + 1, runs.back().range.end);
    }
    return runs;
}

std::optional<UiaAttributeValue> uiaAttribute(const TextAttributes &run, int attribute)
{
    const auto channel = [](float c) { return long(std::lround(std::clamp(c, 0.0f, 1.0f) * 255)); };
    // (TextDecorationLineStyle_Single and _None: mingw-w64's headers have no enum of them.)
    const auto line = [](bool on) { return on ? 1L : 0L; };
    switch (attribute) {
    case UIA_FontNameAttributeId: return run.family;
    case UIA_FontSizeAttributeId: return double(run.fontSize) * 0.75; // (72 points in 96 px)
    case UIA_FontWeightAttributeId: return long(run.weight.value);
    case UIA_IsItalicAttributeId: return run.style == FontStyle::Italic;
    case UIA_ForegroundColorAttributeId:
        return channel(run.color.r) | channel(run.color.g) << 8 | channel(run.color.b) << 16;
    case UIA_UnderlineStyleAttributeId: return line(run.underline);
    case UIA_StrikethroughStyleAttributeId: return line(run.strikethrough);
    default: return std::nullopt;
    }
}

namespace {

// The runs `range` covers: those it overlaps; a degenerate range the one at it (the last at the end).
std::vector<const TextAttributes *> runsIn(std::span<const TextAttributes> runs, Range range)
{
    std::vector<const TextAttributes *> in;
    for (const TextAttributes &run : runs) {
        const bool covered = range.isEmpty() ? run.range.contains(range.start)
                                             : run.range.start < range.end && range.start < run.range.end;
        if (covered)
            in.push_back(&run);
    }
    if (in.empty() && range.isEmpty() && !runs.empty() && range.start >= runs.back().range.end)
        in.push_back(&runs.back());
    return in;
}

} // namespace

RangeAttribute attributeOver(std::span<const TextAttributes> runs, Range range, int attribute)
{
    RangeAttribute over;
    for (const TextAttributes *run : runsIn(runs, range)) {
        const std::optional<UiaAttributeValue> value = uiaAttribute(*run, attribute);
        if (!value)
            return {};
        if (over.value && *over.value != *value)
            return {std::nullopt, true};
        over.value = value;
    }
    return over;
}

std::optional<Range> findAttribute(std::span<const TextAttributes> runs, Range range, int attribute,
                                   const UiaAttributeValue &value, bool backward)
{
    std::vector<const TextAttributes *> in = runsIn(runs, range);
    if (backward)
        std::reverse(in.begin(), in.end());
    for (const TextAttributes *run : in) {
        if (uiaAttribute(*run, attribute) == value)
            return Range{std::max(run->range.start, range.start), std::min(run->range.end, range.end)};
    }
    return std::nullopt;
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
                   public IRangeValueProvider,
                   public ITextProvider2,
                   public IExpandCollapseProvider,
                   public ISelectionItemProvider,
                   public IScrollProvider {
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
        else if (iid == __uuidof(ITextProvider) || iid == __uuidof(ITextProvider2))
            *out = static_cast<ITextProvider2 *>(this);
        else if (iid == __uuidof(IExpandCollapseProvider))
            *out = static_cast<IExpandCollapseProvider *>(this);
        else if (iid == __uuidof(ISelectionItemProvider))
            *out = static_cast<ISelectionItemProvider *>(this);
        else if (iid == __uuidof(IScrollProvider))
            *out = static_cast<IScrollProvider *>(this);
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
        else if ((pattern == UIA_TextPatternId || pattern == UIA_TextPattern2Id) && p.text)
            provider = static_cast<ITextProvider2 *>(this);
        else if (pattern == UIA_ExpandCollapsePatternId && p.expandCollapse)
            provider = static_cast<IExpandCollapseProvider *>(this);
        else if (pattern == UIA_SelectionItemPatternId && p.selectionItem)
            provider = static_cast<ISelectionItemProvider *>(this);
        else if (pattern == UIA_ScrollPatternId && p.scroll)
            provider = static_cast<IScrollProvider *>(this);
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

    // --- IExpandCollapseProvider: the node's click expands and collapses it
    HRESULT STDMETHODCALLTYPE Expand() override { return clickUnless(&AccessibilityStates::expanded, true); }
    HRESULT STDMETHODCALLTYPE Collapse() override { return clickUnless(&AccessibilityStates::expanded, false); }
    HRESULT STDMETHODCALLTYPE get_ExpandCollapseState(ExpandCollapseState *out) override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        *out = ExpandCollapseState(expandCollapseStateOf(n->states));
        return S_OK;
    }

    // --- ISelectionItemProvider: the node's click selects it (one selection in its container)
    HRESULT STDMETHODCALLTYPE Select() override { return clickUnless(&AccessibilityStates::selected, true); }
    HRESULT STDMETHODCALLTYPE AddToSelection() override { return Select(); }
    HRESULT STDMETHODCALLTYPE RemoveFromSelection() override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        return n->states.selected ? UIA_E_INVALIDOPERATION : S_OK; // (one is always selected)
    }
    HRESULT STDMETHODCALLTYPE get_IsSelected(BOOL *out) override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        *out = n->states.selected;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE get_SelectionContainer(IRawElementProviderSimple **out) override
    {
        *out = nullptr;
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        const AccessibilityTree *t = m_exposed->tree();
        *out = static_cast<IRawElementProviderSimple *>(Node::make(m_exposed, t ? t->parentOf(*n) : nullptr));
        return S_OK;
    }

    // --- IScrollProvider: the node's content offset (the core's ScrollTo)
    HRESULT STDMETHODCALLTYPE Scroll(ScrollAmount horizontal, ScrollAmount vertical) override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        const Point now = n->scrollOffset;
        return scrollTo(*n, {now.x + scrollStep(horizontal, n->scrollViewport.width()),
                             now.y + scrollStep(vertical, n->scrollViewport.height())});
    }
    HRESULT STDMETHODCALLTYPE SetScrollPercent(double horizontal, double vertical) override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        return scrollTo(*n, scrollOffsetFor(*n, horizontal, vertical));
    }
    HRESULT STDMETHODCALLTYPE get_HorizontalScrollPercent(double *out) override
    {
        return axis(out, true, &ScrollAxis::percent);
    }
    HRESULT STDMETHODCALLTYPE get_VerticalScrollPercent(double *out) override
    {
        return axis(out, false, &ScrollAxis::percent);
    }
    HRESULT STDMETHODCALLTYPE get_HorizontalViewSize(double *out) override
    {
        return axis(out, true, &ScrollAxis::viewSize);
    }
    HRESULT STDMETHODCALLTYPE get_VerticalViewSize(double *out) override
    {
        return axis(out, false, &ScrollAxis::viewSize);
    }
    HRESULT STDMETHODCALLTYPE get_HorizontallyScrollable(BOOL *out) override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        *out = scrollAxisOf(*n, true).scrollable;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE get_VerticallyScrollable(BOOL *out) override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        *out = scrollAxisOf(*n, false).scrollable;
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
        *out = bstr(valueOf(*n));
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE get_IsReadOnly(BOOL *out) override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        // (A read-only field still names SetValue, and refuses it: not editable.)
        // (Value's and RangeValue's alike: one method of both.)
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

    // --- ITextProvider (a text input's text by ranges)
    HRESULT STDMETHODCALLTYPE GetSelection(SAFEARRAY **out) override;
    HRESULT STDMETHODCALLTYPE GetVisibleRanges(SAFEARRAY **out) override;
    HRESULT STDMETHODCALLTYPE RangeFromChild(IRawElementProviderSimple *, ITextRangeProvider **out) override
    {
        *out = nullptr;
        return E_INVALIDARG; // (a field has no embedded objects)
    }
    HRESULT STDMETHODCALLTYPE RangeFromPoint(UiaPoint point, ITextRangeProvider **out) override;
    HRESULT STDMETHODCALLTYPE get_DocumentRange(ITextRangeProvider **out) override;
    // --- ITextProvider2: the caret where a reader's caret follows it (a field's selection focus)
    HRESULT STDMETHODCALLTYPE RangeFromAnnotation(IRawElementProviderSimple *, ITextRangeProvider **out) override
    {
        *out = nullptr;
        return E_INVALIDARG; // (no annotations)
    }
    HRESULT STDMETHODCALLTYPE GetCaretRange(BOOL *isActive, ITextRangeProvider **out) override;
    HRESULT STDMETHODCALLTYPE get_SupportedTextSelection(SupportedTextSelection *out) override
    {
        // (A field's one selection; a text node has none.)
        const AccessibilityNode *n = node();
        *out = n && n->role == Role::TextInput ? SupportedTextSelection_Single : SupportedTextSelection_None;
        return S_OK;
    }

    // (For text ranges.)
    AccessNodeId id() const { return m_id; }
    const std::shared_ptr<Exposed> &exposed() const { return m_exposed; }
    const AccessibilityNode *found() const { return node(); }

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
    // A click when the state is not yet `wanted` (Expand when collapsed, Select when not selected).
    HRESULT clickUnless(bool AccessibilityStates::*state, bool wanted)
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        return n->states.*state == wanted ? S_OK : act(AccessibilityAction::Click);
    }
    HRESULT scrollTo(const AccessibilityNode &n, Point offset)
    {
        AccessibilityActionRequest request;
        request.action = AccessibilityAction::ScrollTo;
        request.offset = offset;
        perform(m_exposed, n.id, request);
        return S_OK;
    }
    HRESULT axis(double *out, bool horizontal, double ScrollAxis::*field) const
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGone;
        *out = scrollAxisOf(*n, horizontal).*field;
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
    case UIA_LiveSettingPropertyId:
        out->vt = VT_I4;
        out->lVal = liveSettingOf(n->live);
        break;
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

// --- text ranges (TextPattern) ---------------------------------------------------------------------

namespace {

TextUnitKind unitKindOf(TextUnit unit)
{
    switch (unit) {
    case TextUnit_Character: return TextUnitKind::Character;
    case TextUnit_Format: return TextUnitKind::Format;
    case TextUnit_Word: return TextUnitKind::Word;
    case TextUnit_Line: return TextUnitKind::Line;
    case TextUnit_Paragraph: return TextUnitKind::Paragraph;
    case TextUnit_Page:
    case TextUnit_Document: break;
    }
    return TextUnitKind::Document;
}

TextUnits unitsOf(const AccessibilityNode &n, const FontCollection &fonts)
{
    TextUnits u{shownText(n), {}, {}};
    if (n.textLayout)
        for (const TextLine &line : n.textLayout->lines())
            u.lineStarts.push_back(line.start);
    for (const TextAttributes &run : attributeRuns(n, fonts))
        u.formatStarts.push_back(run.range.start);
    return u;
}

void toVariant(const UiaAttributeValue &value, VARIANT *out)
{
    if (const auto *s = std::get_if<std::u16string>(&value)) {
        out->vt = VT_BSTR;
        out->bstrVal = bstr(*s);
    } else if (const auto *d = std::get_if<double>(&value)) {
        out->vt = VT_R8;
        out->dblVal = *d;
    } else if (const auto *l = std::get_if<long>(&value)) {
        out->vt = VT_I4;
        out->lVal = *l;
    } else {
        out->vt = VT_BOOL;
        out->boolVal = std::get<bool>(value) ? VARIANT_TRUE : VARIANT_FALSE;
    }
}

// A client's value to search for, as uiaAttribute() gives values (nullopt: no such value).
std::optional<UiaAttributeValue> fromVariant(const VARIANT &v)
{
    switch (v.vt) {
    case VT_BSTR: return std::u16string(reinterpret_cast<const char16_t *>(v.bstrVal), SysStringLen(v.bstrVal));
    case VT_R8: return v.dblVal;
    case VT_R4: return double(v.fltVal);
    case VT_I4: return long(v.lVal);
    case VT_INT: return long(v.intVal);
    case VT_BOOL: return v.boolVal != VARIANT_FALSE;
    default: return std::nullopt;
    }
}

SAFEARRAY *unknownArray(std::initializer_list<IUnknown *> items)
{
    SAFEARRAY *array = SafeArrayCreateVector(VT_UNKNOWN, 0, ULONG(items.size()));
    LONG i = 0;
    for (IUnknown *item : items) {
        SafeArrayPutElement(array, &i, item); // (AddRefs it)
        item->Release();
        ++i;
    }
    return array;
}

// A range of a text input's text (UTF-16 offsets), resolved against the node each call: the field
// may have changed since (clamped to its text then).
#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wnon-virtual-dtor"
#endif
class TextRange final : public ITextRangeProvider {
public:
    TextRange(std::shared_ptr<Exposed> exposed, AccessNodeId id, Range range)
        : m_exposed(std::move(exposed)), m_id(id), m_range(range)
    { }

    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void **out) override
    {
        if (!out)
            return E_POINTER;
        if (iid == __uuidof(IUnknown) || iid == __uuidof(ITextRangeProvider)) {
            *out = static_cast<ITextRangeProvider *>(this);
            AddRef();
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

    HRESULT STDMETHODCALLTYPE Clone(ITextRangeProvider **out) override
    {
        *out = new TextRange(m_exposed, m_id, m_range);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE Compare(ITextRangeProvider *other, BOOL *out) override
    {
        const TextRange *o = cast(other);
        *out = o && o->m_id == m_id && o->m_range == m_range;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE CompareEndpoints(TextPatternRangeEndpoint endpoint, ITextRangeProvider *other,
                                               TextPatternRangeEndpoint otherEndpoint, int *out) override
    {
        const TextRange *o = cast(other);
        if (!o)
            return E_INVALIDARG;
        *out = at(endpoint) - o->at(otherEndpoint);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE ExpandToEnclosingUnit(TextUnit unit) override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGoneText;
        m_range = unitAt(unitsOf(*n, fonts()), clamped(*n).start, unitKindOf(unit));
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE FindAttribute(TEXTATTRIBUTEID attribute, VARIANT value, BOOL backward,
                                            ITextRangeProvider **out) override
    {
        *out = nullptr;
        const AccessibilityNode *n = node();
        if (!n)
            return kGoneText;
        const std::optional<UiaAttributeValue> wanted = fromVariant(value);
        if (!wanted)
            return S_OK;
        const std::vector<TextAttributes> runs = attributeRuns(*n, fonts());
        if (const std::optional<Range> found = findAttribute(runs, clamped(*n), attribute, *wanted, backward))
            *out = new TextRange(m_exposed, m_id, *found);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE FindText(BSTR text, BOOL backward, BOOL ignoreCase, ITextRangeProvider **out) override
    {
        *out = nullptr;
        const AccessibilityNode *n = node();
        if (!n)
            return kGoneText;
        const Range r = clamped(*n);
        std::u16string hay(shownText(*n).substr(std::size_t(r.start), std::size_t(r.length())));
        std::u16string needle(reinterpret_cast<const char16_t *>(text), text ? SysStringLen(text) : 0);
        if (needle.empty())
            return S_OK;
        if (ignoreCase) {
            CharLowerBuffW(reinterpret_cast<wchar_t *>(hay.data()), DWORD(hay.size()));
            CharLowerBuffW(reinterpret_cast<wchar_t *>(needle.data()), DWORD(needle.size()));
        }
        const std::size_t at = backward ? hay.rfind(needle) : hay.find(needle);
        if (at != std::u16string::npos)
            *out = new TextRange(m_exposed, m_id, {r.start + int(at), r.start + int(at + needle.size())});
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetAttributeValue(TEXTATTRIBUTEID attribute, VARIANT *out) override
    {
        VariantInit(out);
        const AccessibilityNode *n = node();
        if (!n)
            return kGoneText;
        if (attribute == UIA_IsReadOnlyAttributeId) {
            out->vt = VT_BOOL;
            out->boolVal = n->states.editable ? VARIANT_FALSE : VARIANT_TRUE;
            return S_OK;
        }
        const RangeAttribute over = attributeOver(attributeRuns(*n, fonts()), clamped(*n), attribute);
        if (over.value) {
            toVariant(*over.value, out);
            return S_OK;
        }
        out->vt = VT_UNKNOWN;
        return over.mixed ? UiaGetReservedMixedAttributeValue(&out->punkVal)
                          : UiaGetReservedNotSupportedValue(&out->punkVal);
    }
    HRESULT STDMETHODCALLTYPE GetBoundingRectangles(SAFEARRAY **out) override
    {
        *out = nullptr;
        const AccessibilityNode *n = node();
        if (!n)
            return kGoneText;
        std::vector<Rect> rects;
        if (n->textLayout)
            rects = n->textLayout->selectionRects(clamped(*n));
        const float scale = m_exposed->host->scale();
        const Point origin = m_exposed->clientOrigin();
        SAFEARRAY *array = SafeArrayCreateVector(VT_R8, 0, ULONG(rects.size() * 4));
        double *data = nullptr;
        if (array && SUCCEEDED(SafeArrayAccessData(array, reinterpret_cast<void **>(&data)))) {
            for (const Rect &r : rects) {
                const Rect screen = screenBounds(r.translated(n->textOrigin), scale, origin);
                *data++ = screen.origin.x;
                *data++ = screen.origin.y;
                *data++ = screen.size.width;
                *data++ = screen.size.height;
            }
            SafeArrayUnaccessData(array);
        }
        *out = array;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetEnclosingElement(IRawElementProviderSimple **out) override;
    HRESULT STDMETHODCALLTYPE GetText(int maxLength, BSTR *out) override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGoneText;
        const Range r = clamped(*n);
        const int length = maxLength < 0 ? r.length() : std::min(maxLength, r.length());
        *out = bstr(shownText(*n).substr(std::size_t(r.start), std::size_t(length)));
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE Move(TextUnit unit, int count, int *moved) override
    {
        *moved = 0;
        const AccessibilityNode *n = node();
        if (!n)
            return kGoneText;
        // (Collapsed to its start, moved by whole units, then a unit wide again — or kept degenerate.)
        const bool degenerate = m_range.length() == 0;
        const TextUnits u = unitsOf(*n, fonts());
        const int start = moveByUnits(u, clamped(*n).start, unitKindOf(unit), count, *moved);
        m_range = degenerate ? Range{start, start} : unitAt(u, start, unitKindOf(unit));
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE MoveEndpointByUnit(TextPatternRangeEndpoint endpoint, TextUnit unit, int count,
                                                 int *moved) override
    {
        *moved = 0;
        const AccessibilityNode *n = node();
        if (!n)
            return kGoneText;
        const int to = moveByUnits(unitsOf(*n, fonts()), at(endpoint), unitKindOf(unit), count, *moved);
        setEndpoint(endpoint, to);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE MoveEndpointByRange(TextPatternRangeEndpoint endpoint, ITextRangeProvider *other,
                                                  TextPatternRangeEndpoint otherEndpoint) override
    {
        const TextRange *o = cast(other);
        if (!o)
            return E_INVALIDARG;
        setEndpoint(endpoint, o->at(otherEndpoint));
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE Select() override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGoneText;
        AccessibilityActionRequest request;
        request.action = AccessibilityAction::SetSelection;
        request.range = clamped(*n);
        perform(m_exposed, n->id, request);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE AddToSelection() override { return UIA_E_INVALIDOPERATION; } // (one selection)
    HRESULT STDMETHODCALLTYPE RemoveFromSelection() override { return UIA_E_INVALIDOPERATION; }
    HRESULT STDMETHODCALLTYPE ScrollIntoView(BOOL) override
    {
        const AccessibilityNode *n = node();
        if (!n)
            return kGoneText;
        AccessibilityActionRequest request;
        request.action = AccessibilityAction::ScrollIntoView;
        perform(m_exposed, n->id, request);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetChildren(SAFEARRAY **out) override
    {
        *out = SafeArrayCreateVector(VT_UNKNOWN, 0, 0);
        return S_OK;
    }

    Range range() const { return m_range; }

private:
    static constexpr HRESULT kGoneText = HRESULT(0x80040201L);
    ~TextRange() = default;
    const FontCollection &fonts() const { return m_exposed->window->app().textSystem().fonts(); }
    static const TextRange *cast(ITextRangeProvider *p)
    {
        // (Ranges from other providers are not ours: UIA compares ranges of one text only.)
        return dynamic_cast<const TextRange *>(p);
    }
    const AccessibilityNode *node() const { return m_exposed->find(m_id); }
    Range clamped(const AccessibilityNode &n) const
    {
        const int length = int(shownText(n).size());
        const int start = std::clamp(m_range.start, 0, length);
        return {start, std::clamp(m_range.end, start, length)};
    }
    int at(TextPatternRangeEndpoint endpoint) const
    {
        return endpoint == TextPatternRangeEndpoint_Start ? m_range.start : m_range.end;
    }
    void setEndpoint(TextPatternRangeEndpoint endpoint, int to)
    {
        // (An endpoint moved past the other drags it along.)
        if (endpoint == TextPatternRangeEndpoint_Start)
            m_range = {to, std::max(to, m_range.end)};
        else
            m_range = {std::min(to, m_range.start), to};
    }

    std::shared_ptr<Exposed> m_exposed;
    AccessNodeId m_id;
    Range m_range;
    std::atomic<ULONG> m_refs{1};
};
#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

} // namespace

HRESULT TextRange::GetEnclosingElement(IRawElementProviderSimple **out)
{
    *out = nullptr;
    const AccessibilityNode *n = node();
    if (!n)
        return kGoneText;
    *out = static_cast<IRawElementProviderSimple *>(Node::make(m_exposed, n));
    return S_OK;
}

HRESULT Node::GetCaretRange(BOOL *isActive, ITextRangeProvider **out)
{
    *isActive = FALSE;
    *out = nullptr;
    const AccessibilityNode *n = node();
    if (!n)
        return kGone;
    // (A text node has no caret: a degenerate range at its start, not active.)
    const int at = n->role == Role::TextInput ? n->selection.focus : 0;
    *isActive = n->role == Role::TextInput && n->states.focused;
    *out = new TextRange(m_exposed, n->id, {at, at});
    return S_OK;
}

HRESULT Node::GetSelection(SAFEARRAY **out)
{
    *out = nullptr;
    const AccessibilityNode *n = node();
    if (!n)
        return kGone;
    if (n->role != Role::TextInput) {
        *out = SafeArrayCreateVector(VT_UNKNOWN, 0, 0); // (no selection in a text node)
        return S_OK;
    }
    const Range r = n->selection.range();
    *out = unknownArray({static_cast<ITextRangeProvider *>(new TextRange(m_exposed, n->id, r))});
    return S_OK;
}

HRESULT Node::GetVisibleRanges(SAFEARRAY **out)
{
    *out = nullptr;
    const AccessibilityNode *n = node();
    if (!n)
        return kGone;
    *out = unknownArray(
            {static_cast<ITextRangeProvider *>(new TextRange(m_exposed, n->id, {0, int(shownText(*n).size())}))});
    return S_OK;
}

HRESULT Node::RangeFromPoint(UiaPoint point, ITextRangeProvider **out)
{
    *out = nullptr;
    const AccessibilityNode *n = node();
    if (!n)
        return kGone;
    int offset = 0;
    if (n->textLayout) {
        const Point origin = m_exposed->clientOrigin();
        const float scale = m_exposed->host->scale();
        const Point p{float((point.x - origin.x) / scale) - n->textOrigin.x,
                      float((point.y - origin.y) / scale) - n->textOrigin.y};
        offset = n->textLayout->offsetAt(p);
    }
    *out = new TextRange(m_exposed, n->id, {offset, offset});
    return S_OK;
}

HRESULT Node::get_DocumentRange(ITextRangeProvider **out)
{
    *out = nullptr;
    const AccessibilityNode *n = node();
    if (!n)
        return kGone;
    *out = new TextRange(m_exposed, n->id, {0, int(shownText(*n).size())});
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
        default:
            if (n)
                for (const UiaEventCall &call : uiaEventsFor(e, *n))
                    make(n, call);
            break;
        }
    }

    void make(const AccessibilityNode *n, const UiaEventCall &call)
    {
        withProvider(n, [&call](IRawElementProviderSimple *p) {
            switch (call.kind) {
            case UiaEventCall::Kind::Event: UiaRaiseAutomationEvent(p, call.id); break;
            case UiaEventCall::Kind::Property: {
                VARIANT before, after;
                VariantInit(&before);
                VariantInit(&after);
                toVariant(call.value, &after);
                UiaRaiseAutomationPropertyChangedEvent(p, call.id, before, after);
                VariantClear(&after);
                break;
            }
            case UiaEventCall::Kind::Notification: {
                BSTR text = bstr(std::get<std::u16string>(call.value));
                BSTR activity = SysAllocString(L"brulion-pane");
                UiaRaiseNotificationEvent(p, NotificationKind_Other, NotificationProcessing_ImportantMostRecent, text,
                                          activity);
                SysFreeString(activity);
                SysFreeString(text);
                break;
            }
            }
        });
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
