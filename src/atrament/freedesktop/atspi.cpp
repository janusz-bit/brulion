#include "freedesktop/atspi.h"

#include "freedesktop/xkbinput.h"
#include "ui/platform.h"
#include "ui/window.h"

#include <dbus/dbus.h>

#include <algorithm>
#include <charconv>
#include <cmath>
#include <cstring>
#include <iterator>
#include <map>
#include <tuple>

namespace brulion::atrament::freedesktop {

// --- the pure parts --------------------------------------------------------------------------------

namespace {

// AT-SPI's enums (atspi-constants.h, stable): the roles and the states used.
namespace role {
constexpr std::uint32_t checkBox = 7, columnHeader = 10, dialog = 16, frame = 23, image = 27, list = 31, listItem = 32,
                        menuItem = 35, pageTab = 37, pageTabList = 38, panel = 39, passwordText = 40, progressBar = 42,
                        pushButton = 43, radioButton = 44, scrollPane = 49, separator = 50, slider = 51, table = 55,
                        tableCell = 56, toggleButton = 62, application = 75, entry = 79, heading = 83, link = 88,
                        tableRow = 90, staticText = 116;
}
namespace state {
constexpr std::uint32_t active = 1, checked = 4, collapsed = 5, editable = 7, enabled = 8, expandable = 9,
                        expanded = 10, focusable = 11, focused = 12, multiLine = 17, selectable = 22, selected = 23,
                        sensitive = 24, showing = 25, singleLine = 26, visible = 30, indeterminate = 32, checkable = 41,
                        readOnly = 43;
}

struct RoleInfo {
    std::uint32_t atspi;
    std::string_view name;
};
// In Role's order.
constexpr RoleInfo kRoles[] = {
        {role::panel, "panel"},
        {role::frame, "frame"},
        {role::panel, "panel"},
        {role::pushButton, "push button"},
        {role::checkBox, "check box"},
        {role::radioButton, "radio button"},
        {role::toggleButton, "toggle button"},
        {role::link, "link"},
        {role::staticText, "static"},
        {role::heading, "heading"},
        {role::entry, "entry"},
        {role::list, "list"},
        {role::listItem, "list item"},
        {role::image, "image"},
        {role::scrollPane, "scroll pane"},
        {role::pageTabList, "page tab list"},
        {role::pageTab, "page tab"},
        {role::menuItem, "menu item"},
        {role::separator, "separator"},
        {role::progressBar, "progress bar"},
        {role::slider, "slider"},
        {role::dialog, "dialog"},
        {role::table, "table"},
        {role::tableRow, "table row"},
        {role::tableCell, "table cell"},
        {role::columnHeader, "column header"},
};
static_assert(std::size(kRoles) == std::size_t(Role::ColumnHeader) + 1);

void set(std::array<std::uint32_t, 2> &words, std::uint32_t bit, bool on = true)
{
    if (on)
        words[bit / 32] |= 1u << (bit % 32);
}

} // namespace

std::uint32_t atspiRole(Role r, const AccessibilityStates &states)
{
    if (r == Role::TextInput && states.password)
        return role::passwordText;
    return kRoles[std::size_t(r)].atspi;
}

std::string_view atspiRoleName(Role r)
{
    return kRoles[std::size_t(r)].name;
}

std::array<std::uint32_t, 2> atspiStates(const AccessibilityNode &n, bool windowActive)
{
    const AccessibilityStates &s = n.states;
    std::array<std::uint32_t, 2> w{};
    set(w, state::enabled, !s.disabled);
    set(w, state::sensitive, !s.disabled);
    set(w, state::visible, !s.offscreen);
    set(w, state::showing, !s.offscreen);
    set(w, state::active, n.role == Role::Window && windowActive);
    set(w, state::focusable, s.focusable);
    set(w, state::focused, s.focused);
    set(w, state::selectable, s.selectable);
    set(w, state::selected, s.selected);
    set(w, state::checkable, s.checkable);
    set(w, state::checked, s.checked);
    set(w, state::indeterminate, s.mixed);
    set(w, state::expandable, s.expandable);
    set(w, state::expanded, s.expandable && s.expanded);
    set(w, state::collapsed, s.expandable && !s.expanded);
    const bool input = n.role == Role::TextInput;
    set(w, state::editable, input && s.editable);
    set(w, state::readOnly, input && !s.editable);
    set(w, state::multiLine, input && s.multiline);
    set(w, state::singleLine, input && !s.multiline);
    return w;
}

std::string atspiPath(int window, AccessNodeId node)
{
    return "/org/a11y/atspi/accessible/" + std::to_string(window) + "_" + std::to_string(node);
}

std::optional<AtspiObject> atspiObjectOf(std::string_view path)
{
    constexpr std::string_view prefix = "/org/a11y/atspi/accessible/";
    if (!path.starts_with(prefix))
        return std::nullopt;
    path.remove_prefix(prefix.size());
    const std::size_t underscore = path.find('_');
    if (underscore == std::string_view::npos)
        return std::nullopt;
    AtspiObject o;
    const auto [w, we] = std::from_chars(path.data(), path.data() + underscore, o.window);
    const auto [n, ne] = std::from_chars(path.data() + underscore + 1, path.data() + path.size(), o.node);
    if (we != std::errc() || w != path.data() + underscore || ne != std::errc() || n != path.data() + path.size()
        || o.window < 0)
        return std::nullopt;
    return o;
}

std::vector<std::string_view> atspiInterfaces(const AccessibilityNode &n)
{
    std::vector<std::string_view> i{"org.a11y.atspi.Accessible", "org.a11y.atspi.Component"};
    if (n.actions & actionBit(AccessibilityAction::Click))
        i.emplace_back("org.a11y.atspi.Action");
    if (n.role == Role::TextInput || n.role == Role::Text || n.role == Role::Heading)
        i.emplace_back("org.a11y.atspi.Text");
    if (n.hasRange)
        i.emplace_back("org.a11y.atspi.Value");
    return i;
}

namespace {

constexpr const char *kObjectEvents = "org.a11y.atspi.Event.Object";
using Signals = std::vector<AtspiSignal>;

Signals noSignals(const AccessibilityEvent &, const AccessibilityTree &)
{
    return {};
}
// The focus (none when it left the window).
Signals focusSignals(const AccessibilityEvent &e, const AccessibilityTree &)
{
    if (!e.node)
        return {};
    return {{kObjectEvents, "StateChanged", "focused", 1, e.node},
            {"org.a11y.atspi.Event.Focus", "Focus", "", 0, e.node}};
}
// "checked", as the node is now (the other states: not yet).
Signals stateSignals(const AccessibilityEvent &e, const AccessibilityTree &tree)
{
    const AccessibilityNode *node = tree.find(e.node);
    if (!e.changed.checked || !node)
        return {};
    return {{kObjectEvents, "StateChanged", "checked", node->states.checked ? 1 : 0, e.node}};
}
Signals nameSignals(const AccessibilityEvent &e, const AccessibilityTree &)
{
    return {{kObjectEvents, "PropertyChange", "accessible-name", 0, e.node}};
}
Signals valueSignals(const AccessibilityEvent &e, const AccessibilityTree &)
{
    return {{kObjectEvents, "PropertyChange", "accessible-value", 0, e.node}};
}
// Children added (or a whole tree), from the parent.
Signals addedSignals(const AccessibilityEvent &e, const AccessibilityTree &)
{
    return {{kObjectEvents, "ChildrenChanged", "add", 0, e.parent ? e.parent : e.node}};
}
Signals removedSignals(const AccessibilityEvent &e, const AccessibilityTree &)
{
    return {{kObjectEvents, "ChildrenChanged", "remove", 0, e.parent ? e.parent : e.node}};
}

} // namespace

std::vector<AtspiSignal> atspiSignals(const AccessibilityEvent &e, const AccessibilityTree &tree)
{
    using T = AccessibilityEvent::Type;
    using SignalsOf = Signals (*)(const AccessibilityEvent &, const AccessibilityTree &);
    static const std::map<T, SignalsOf> table{
            {T::Added, addedSignals},        {T::Removed, removedSignals},  {T::ChildrenChanged, addedSignals},
            {T::Focus, focusSignals},        {T::NameChanged, nameSignals}, {T::ValueChanged, valueSignals},
            {T::StateChanged, stateSignals}, {T::TreeReset, addedSignals},
    };
    const auto it = table.find(e.type);
    return (it != table.end() ? it->second : noSignals)(e, tree);
}

// --- the bridge -----------------------------------------------------------------------------------

struct AtspiBridge::State {
    DBusConnection *bus = nullptr;
    std::string appName;
    std::string busName;    // ours on the accessibility bus
    std::string parentName; // the registry's root (Embed's answer)
    std::string parentPath;
    struct Exposed {
        PlatformWindow *host = nullptr;
        Window *window = nullptr;
    };
    std::vector<Exposed> windows; // by index (a gone one: nulls)

    Window *windowAt(int index) const
    {
        return index >= 0 && std::size_t(index) < windows.size() ? windows[std::size_t(index)].window : nullptr;
    }
    int indexOf(const Window &w) const
    {
        for (std::size_t i = 0; i < windows.size(); ++i)
            if (windows[i].window == &w)
                return int(i);
        return -1;
    }
    int indexOfHost(const PlatformWindow &h) const
    {
        for (std::size_t i = 0; i < windows.size(); ++i)
            if (windows[i].host == &h && windows[i].window)
                return int(i);
        return -1;
    }
};

namespace {

using State = AtspiBridge::State;

// --- marshalling helpers

void appendString(DBusMessageIter &it, std::string_view s)
{
    const std::string copy(s);
    const char *p = copy.c_str();
    dbus_message_iter_append_basic(&it, DBUS_TYPE_STRING, &p);
}
void appendU16(DBusMessageIter &it, std::u16string_view s)
{
    appendString(it, utf8FromUtf16(s));
}
void appendInt(DBusMessageIter &it, std::int32_t v)
{
    dbus_message_iter_append_basic(&it, DBUS_TYPE_INT32, &v);
}
void appendUint(DBusMessageIter &it, std::uint32_t v)
{
    dbus_message_iter_append_basic(&it, DBUS_TYPE_UINT32, &v);
}
void appendBool(DBusMessageIter &it, bool v)
{
    const dbus_bool_t b = v;
    dbus_message_iter_append_basic(&it, DBUS_TYPE_BOOLEAN, &b);
}
void appendDouble(DBusMessageIter &it, double v)
{
    dbus_message_iter_append_basic(&it, DBUS_TYPE_DOUBLE, &v);
}
// An object reference (so): a bus name and a path.
void appendRef(DBusMessageIter &it, std::string_view name, std::string_view path)
{
    DBusMessageIter s;
    dbus_message_iter_open_container(&it, DBUS_TYPE_STRUCT, nullptr, &s);
    appendString(s, name);
    const std::string p(path);
    const char *cp = p.c_str();
    dbus_message_iter_append_basic(&s, DBUS_TYPE_OBJECT_PATH, &cp);
    dbus_message_iter_close_container(&it, &s);
}
template<class F>
void appendVariant(DBusMessageIter &it, const char *signature, F &&fill)
{
    DBusMessageIter v;
    dbus_message_iter_open_container(&it, DBUS_TYPE_VARIANT, signature, &v);
    fill(v);
    dbus_message_iter_close_container(&it, &v);
}
std::int32_t intArg(DBusMessage *m, int index)
{
    DBusMessageIter it;
    if (!dbus_message_iter_init(m, &it))
        return 0;
    for (int i = 0; i < index && dbus_message_iter_next(&it);)
        ++i;
    std::int32_t v = 0;
    if (dbus_message_iter_get_arg_type(&it) == DBUS_TYPE_INT32
        || dbus_message_iter_get_arg_type(&it) == DBUS_TYPE_UINT32)
        dbus_message_iter_get_basic(&it, &v);
    return v;
}
std::string stringArg(DBusMessage *m, int index)
{
    DBusMessageIter it;
    if (!dbus_message_iter_init(m, &it))
        return {};
    for (int i = 0; i < index && dbus_message_iter_next(&it);)
        ++i;
    const char *s = nullptr;
    if (dbus_message_iter_get_arg_type(&it) == DBUS_TYPE_STRING)
        dbus_message_iter_get_basic(&it, &s);
    return s ? s : "";
}

// --- one request about one object

// The object a request names: the application's root, or a window's node.
struct Target {
    State &s;
    bool root = false;
    int windowIndex = -1;
    Window *window = nullptr;
    const AccessibilityNode *node = nullptr;

    const AccessibilityTree *tree() const { return window ? &window->accessibilityTree() : nullptr; }
    std::string pathOf(const AccessibilityNode *n) const
    {
        return n ? atspiPath(windowIndex, n->id) : std::string(kAtspiRoot);
    }
    void appendSelf(DBusMessageIter &it) const
    {
        appendRef(it, s.busName, root ? std::string(kAtspiRoot) : pathOf(node));
    }
    void appendParent(DBusMessageIter &it) const
    {
        if (root)
            return appendRef(it, s.parentName, s.parentPath);
        const AccessibilityNode *parent = tree()->parentOf(*node);
        appendRef(it, s.busName, parent ? pathOf(parent) : std::string(kAtspiRoot));
    }
    int childCount() const
    {
        if (!root)
            return node->childCount;
        return int(std::count_if(s.windows.begin(), s.windows.end(), [](const State::Exposed &e) {
            return e.window && e.window->accessibilityTree().root();
        }));
    }
    // The child's reference, or none.
    bool appendChild(DBusMessageIter &it, int index) const
    {
        if (!root) {
            const AccessibilityNode *c = tree()->child(*node, index);
            if (c)
                appendRef(it, s.busName, pathOf(c));
            return c;
        }
        int k = 0;
        for (std::size_t w = 0; w < s.windows.size(); ++w) {
            const Window *win = s.windows[w].window;
            const AccessibilityNode *r = win ? win->accessibilityTree().root() : nullptr;
            if (r && k++ == index) {
                appendRef(it, s.busName, atspiPath(int(w), r->id));
                return true;
            }
        }
        return false;
    }
    std::u16string name() const
    {
        if (root)
            return utf16FromUtf8(s.appName);
        return std::u16string(node->name.empty() && node->role == Role::Window ? utf16FromUtf8(s.appName)
                                                                               : std::u16string(node->name));
    }
    bool active() const
    {
        const auto &e = s.windows[std::size_t(windowIndex)];
        return e.host && e.host->isActive();
    }
};

std::optional<Target> targetOf(State &s, const char *path)
{
    if (!path)
        return std::nullopt;
    if (kAtspiRoot == path)
        return Target{s, true};
    const std::optional<AtspiObject> o = atspiObjectOf(path);
    Window *w = o ? s.windowAt(o->window) : nullptr;
    const AccessibilityNode *n = w ? w->accessibilityTree().find(o->node) : nullptr;
    if (!n)
        return std::nullopt;
    return Target{s, false, o->window, w, n};
}

// --- the methods: one function each, by interface and name

using Out = DBusMessageIter;
using MethodFn = void (*)(const Target &, DBusMessage *, Out &);
struct Method {
    std::string_view iface;
    std::string_view member;
    MethodFn fn;
    bool onRoot; // the application's root answers it too
};

// org.a11y.atspi.Accessible
void getChildAtIndex(const Target &t, DBusMessage *m, Out &o)
{
    if (!t.appendChild(o, intArg(m, 0)))
        appendRef(o, "", "/org/a11y/atspi/null");
}
void getChildren(const Target &t, DBusMessage *, Out &o)
{
    DBusMessageIter a;
    dbus_message_iter_open_container(&o, DBUS_TYPE_ARRAY, "(so)", &a);
    for (int i = 0; i < t.childCount(); ++i)
        t.appendChild(a, i);
    dbus_message_iter_close_container(&o, &a);
}
void getIndexInParent(const Target &t, DBusMessage *, Out &o)
{
    appendInt(o, t.root ? -1 : t.node->indexInParent);
}
void getRelationSet(const Target &, DBusMessage *, Out &o)
{
    DBusMessageIter a;
    dbus_message_iter_open_container(&o, DBUS_TYPE_ARRAY, "(ua(so))", &a);
    dbus_message_iter_close_container(&o, &a);
}
void getRole(const Target &t, DBusMessage *, Out &o)
{
    appendUint(o, t.root ? role::application : atspiRole(t.node->role, t.node->states));
}
void getRoleName(const Target &t, DBusMessage *, Out &o)
{
    appendString(o, t.root ? "application" : atspiRoleName(t.node->role));
}
void getState(const Target &t, DBusMessage *, Out &o)
{
    DBusMessageIter a;
    dbus_message_iter_open_container(&o, DBUS_TYPE_ARRAY, "u", &a);
    const std::array<std::uint32_t, 2> w = t.root ? std::array<std::uint32_t, 2>{} : atspiStates(*t.node, t.active());
    appendUint(a, w[0]);
    appendUint(a, w[1]);
    dbus_message_iter_close_container(&o, &a);
}
// A heading's level as its "level" attribute.
void getAttributes(const Target &t, DBusMessage *, Out &o)
{
    DBusMessageIter a, e;
    dbus_message_iter_open_container(&o, DBUS_TYPE_ARRAY, "{ss}", &a);
    if (!t.root && t.node->level > 0) {
        dbus_message_iter_open_container(&a, DBUS_TYPE_DICT_ENTRY, nullptr, &e);
        appendString(e, "level");
        appendString(e, std::to_string(t.node->level));
        dbus_message_iter_close_container(&a, &e);
    }
    dbus_message_iter_close_container(&o, &a);
}
void getApplication(const Target &t, DBusMessage *, Out &o)
{
    appendRef(o, t.s.busName, kAtspiRoot);
}
void getInterfaces(const Target &t, DBusMessage *, Out &o)
{
    DBusMessageIter a;
    dbus_message_iter_open_container(&o, DBUS_TYPE_ARRAY, "s", &a);
    const std::vector<std::string_view> names =
            t.root ? std::vector<std::string_view>{"org.a11y.atspi.Accessible", "org.a11y.atspi.Application"}
                   : atspiInterfaces(*t.node);
    for (std::string_view i : names)
        appendString(a, i);
    dbus_message_iter_close_container(&o, &a);
}

// org.a11y.atspi.Component (window coordinates: Wayland has no others)
void appendInts(Out &o, std::initializer_list<float> values)
{
    for (float v : values)
        appendInt(o, std::int32_t(std::lround(v)));
}
void getExtents(const Target &t, DBusMessage *, Out &o)
{
    DBusMessageIter st;
    dbus_message_iter_open_container(&o, DBUS_TYPE_STRUCT, nullptr, &st);
    const Rect b = t.node->bounds;
    appendInts(st, {b.origin.x, b.origin.y, b.size.width, b.size.height});
    dbus_message_iter_close_container(&o, &st);
}
void getPosition(const Target &t, DBusMessage *, Out &o)
{
    appendInts(o, {t.node->bounds.origin.x, t.node->bounds.origin.y});
}
void getSize(const Target &t, DBusMessage *, Out &o)
{
    appendInts(o, {t.node->bounds.size.width, t.node->bounds.size.height});
}
Point pointArg(DBusMessage *m)
{
    return {float(intArg(m, 0)), float(intArg(m, 1))};
}
void contains(const Target &t, DBusMessage *m, Out &o)
{
    appendBool(o, t.node->bounds.contains(pointArg(m)));
}
void getAccessibleAtPoint(const Target &t, DBusMessage *m, Out &o)
{
    const AccessibilityNode *hit = t.tree()->hitTest(pointArg(m));
    appendRef(o, hit ? t.s.busName : "", hit ? t.pathOf(hit) : "/org/a11y/atspi/null");
}
void getLayer(const Target &, DBusMessage *, Out &o)
{
    appendUint(o, 3); // (ATSPI_LAYER_WIDGET)
}
void getMdiZOrder(const Target &, DBusMessage *, Out &o)
{
    const std::int16_t z = 0;
    dbus_message_iter_append_basic(&o, DBUS_TYPE_INT16, &z);
}
void getAlpha(const Target &, DBusMessage *, Out &o)
{
    appendDouble(o, 1.0);
}
bool perform(const Target &t, const AccessibilityActionRequest &r)
{
    return t.window->performAccessibilityAction(t.node->id, r);
}
void grabFocus(const Target &t, DBusMessage *, Out &o)
{
    appendBool(o, perform(t, {AccessibilityAction::Focus, {}, {}, 0, {}}));
}

// org.a11y.atspi.Action: one, "click"
void getActions(const Target &, DBusMessage *, Out &o)
{
    DBusMessageIter a, st;
    dbus_message_iter_open_container(&o, DBUS_TYPE_ARRAY, "(sss)", &a);
    dbus_message_iter_open_container(&a, DBUS_TYPE_STRUCT, nullptr, &st);
    for (const char *field : {"click", "", ""})
        appendString(st, field);
    dbus_message_iter_close_container(&a, &st);
    dbus_message_iter_close_container(&o, &a);
}
void getActionName(const Target &, DBusMessage *m, Out &o)
{
    appendString(o, intArg(m, 0) == 0 ? "click" : "");
}
void emptyString(const Target &, DBusMessage *, Out &o)
{
    appendString(o, "");
}
void doAction(const Target &t, DBusMessage *m, Out &o)
{
    appendBool(o, intArg(m, 0) == 0 && perform(t, {AccessibilityAction::Click, {}, {}, 0, {}}));
}

// org.a11y.atspi.Text: the node's text (a field's value, else its name), the caret
std::u16string textOf(const Target &t)
{
    return std::u16string(t.node->role == Role::TextInput ? t.node->value : t.node->name);
}
void getText(const Target &t, DBusMessage *m, Out &o)
{
    const std::u16string all = textOf(t);
    const int length = int(all.size());
    const int from = std::clamp(intArg(m, 0), 0, length);
    const int to = intArg(m, 1) < 0 ? length : std::clamp(intArg(m, 1), from, length);
    appendU16(o, std::u16string_view(all).substr(std::size_t(from), std::size_t(to - from)));
}
void setCaretOffset(const Target &t, DBusMessage *m, Out &o)
{
    appendBool(o, perform(t, {AccessibilityAction::SetSelection, {}, {intArg(m, 0), intArg(m, 0)}, 0, {}}));
}

constexpr std::string_view kAccessible = "org.a11y.atspi.Accessible", kComponent = "org.a11y.atspi.Component",
                           kAction = "org.a11y.atspi.Action", kText = "org.a11y.atspi.Text";
const Method kMethods[] = {
        {kAccessible, "GetChildAtIndex", getChildAtIndex, true},
        {kAccessible, "GetChildren", getChildren, true},
        {kAccessible, "GetIndexInParent", getIndexInParent, true},
        {kAccessible, "GetRelationSet", getRelationSet, true},
        {kAccessible, "GetRole", getRole, true},
        {kAccessible, "GetRoleName", getRoleName, true},
        {kAccessible, "GetLocalizedRoleName", getRoleName, true},
        {kAccessible, "GetState", getState, true},
        {kAccessible, "GetAttributes", getAttributes, true},
        {kAccessible, "GetApplication", getApplication, true},
        {kAccessible, "GetInterfaces", getInterfaces, true},
        {kComponent, "GetExtents", getExtents, false},
        {kComponent, "GetPosition", getPosition, false},
        {kComponent, "GetSize", getSize, false},
        {kComponent, "Contains", contains, false},
        {kComponent, "GetAccessibleAtPoint", getAccessibleAtPoint, false},
        {kComponent, "GetLayer", getLayer, false},
        {kComponent, "GetMDIZOrder", getMdiZOrder, false},
        {kComponent, "GetAlpha", getAlpha, false},
        {kComponent, "GrabFocus", grabFocus, false},
        {kAction, "GetActions", getActions, false},
        {kAction, "GetName", getActionName, false},
        {kAction, "GetLocalizedName", getActionName, false},
        {kAction, "GetDescription", emptyString, false},
        {kAction, "GetKeyBinding", emptyString, false},
        {kAction, "DoAction", doAction, false},
        {kText, "GetText", getText, false},
        {kText, "SetCaretOffset", setCaretOffset, false},
};

// --- the properties: their interface, name, signature, whether a target has them and their value

struct Property {
    std::string_view iface;
    const char *name;
    const char *signature;
    bool (*has)(const Target &);
    void (*get)(const Target &, Out &);
};
bool always(const Target &)
{
    return true;
}
bool onNode(const Target &t)
{
    return !t.root;
}
bool onRoot(const Target &t)
{
    return t.root;
}
bool ranged(const Target &t)
{
    return !t.root && t.node->hasRange;
}
const Property kProperties[] = {
        {kAccessible, "Name", "s", always, [](const Target &t, Out &o) { appendU16(o, t.name()); }},
        {kAccessible, "Description", "s", always,
         [](const Target &t, Out &o) { appendU16(o, t.root ? u"" : t.node->description); }},
        {kAccessible, "Parent", "(so)", always, [](const Target &t, Out &o) { t.appendParent(o); }},
        {kAccessible, "ChildCount", "i", always, [](const Target &t, Out &o) { appendInt(o, t.childCount()); }},
        {kAccessible, "Locale", "s", always, [](const Target &, Out &o) { appendString(o, ""); }},
        {kAccessible, "AccessibleId", "s", onNode,
         [](const Target &t, Out &o) { appendString(o, std::to_string(t.node->id)); }},
        {"org.a11y.atspi.Application", "ToolkitName", "s", onRoot,
         [](const Target &, Out &o) { appendString(o, "Atrament"); }},
        {"org.a11y.atspi.Application", "Version", "s", onRoot, [](const Target &, Out &o) { appendString(o, "1"); }},
        {"org.a11y.atspi.Application", "AtspiVersion", "s", onRoot,
         [](const Target &, Out &o) { appendString(o, "2.1"); }},
        {"org.a11y.atspi.Application", "Id", "i", onRoot, [](const Target &, Out &o) { appendInt(o, 0); }},
        {kAction, "NActions", "i", onNode, [](const Target &, Out &o) { appendInt(o, 1); }},
        {kText, "CharacterCount", "i", onNode, [](const Target &t, Out &o) { appendInt(o, int(textOf(t).size())); }},
        {kText, "CaretOffset", "i", onNode, [](const Target &t, Out &o) { appendInt(o, t.node->selection.focus); }},
        {"org.a11y.atspi.Value", "MinimumValue", "d", ranged,
         [](const Target &t, Out &o) { appendDouble(o, t.node->range.min); }},
        {"org.a11y.atspi.Value", "MaximumValue", "d", ranged,
         [](const Target &t, Out &o) { appendDouble(o, t.node->range.max); }},
        {"org.a11y.atspi.Value", "MinimumIncrement", "d", ranged,
         [](const Target &t, Out &o) { appendDouble(o, t.node->range.step); }},
        {"org.a11y.atspi.Value", "CurrentValue", "d", ranged,
         [](const Target &t, Out &o) { appendDouble(o, t.node->range.value); }},
};

const Property *propertyOf(const Target &t, std::string_view iface, std::string_view name)
{
    for (const Property &p : kProperties)
        if (p.iface == iface && name == p.name && p.has(t))
            return &p;
    return nullptr;
}
void appendProperty(const Target &t, const Property &p, Out &o)
{
    appendVariant(o, p.signature, [&](DBusMessageIter &v) { p.get(t, v); });
}

DBusMessage *propertiesGet(const Target &t, DBusMessage *m)
{
    const Property *p = propertyOf(t, stringArg(m, 0), stringArg(m, 1));
    if (!p)
        return dbus_message_new_error(m, DBUS_ERROR_UNKNOWN_PROPERTY, "no such property");
    DBusMessage *out = dbus_message_new_method_return(m);
    DBusMessageIter it;
    dbus_message_iter_init_append(out, &it);
    appendProperty(t, *p, it);
    return out;
}
DBusMessage *propertiesGetAll(const Target &t, DBusMessage *m)
{
    DBusMessage *out = dbus_message_new_method_return(m);
    DBusMessageIter it, a, e;
    dbus_message_iter_init_append(out, &it);
    dbus_message_iter_open_container(&it, DBUS_TYPE_ARRAY, "{sv}", &a);
    const std::string iface = stringArg(m, 0);
    for (const Property &p : kProperties) {
        if (p.iface != iface || !p.has(t))
            continue;
        dbus_message_iter_open_container(&a, DBUS_TYPE_DICT_ENTRY, nullptr, &e);
        appendString(e, p.name);
        appendProperty(t, p, e);
        dbus_message_iter_close_container(&a, &e);
    }
    dbus_message_iter_close_container(&it, &a);
    return out;
}
// A slider's value set (Value.CurrentValue): the node's SetValue.
DBusMessage *propertiesSet(const Target &t, DBusMessage *m)
{
    DBusMessageIter it, v;
    double number = 0;
    const bool value = !t.root && t.node->hasRange && stringArg(m, 1) == "CurrentValue"
                       && dbus_message_iter_init(m, &it) && dbus_message_iter_next(&it) && dbus_message_iter_next(&it)
                       && dbus_message_iter_get_arg_type(&it) == DBUS_TYPE_VARIANT;
    if (!value)
        return dbus_message_new_error(m, DBUS_ERROR_PROPERTY_READ_ONLY, "read only");
    dbus_message_iter_recurse(&it, &v);
    if (dbus_message_iter_get_arg_type(&v) == DBUS_TYPE_DOUBLE)
        dbus_message_iter_get_basic(&v, &number);
    perform(t, {AccessibilityAction::SetValue, {}, {}, float(number), {}});
    return dbus_message_new_method_return(m);
}

// Properties.Get, GetAll or Set; null for another member.
DBusMessage *propertiesCall(const Target &t, DBusMessage *m, std::string_view member)
{
    using Call = DBusMessage *(*)(const Target &, DBusMessage *);
    static const std::map<std::string_view, Call> calls{
            {"Get", propertiesGet}, {"GetAll", propertiesGetAll}, {"Set", propertiesSet}};
    const auto it = calls.find(member);
    return it != calls.end() ? it->second(t, m) : nullptr;
}

// The answer to a call on a target: a method's, a property's, or an error.
DBusMessage *answer(const Target &t, DBusMessage *m, std::string_view iface, std::string_view member)
{
    if (iface == "org.freedesktop.DBus.Properties")
        if (DBusMessage *out = propertiesCall(t, m, member))
            return out;
    for (const Method &method : kMethods) {
        if (method.iface != iface || method.member != member || (t.root && !method.onRoot))
            continue;
        DBusMessage *out = dbus_message_new_method_return(m);
        DBusMessageIter it;
        dbus_message_iter_init_append(out, &it);
        method.fn(t, m, it);
        return out;
    }
    return dbus_message_new_error(m, DBUS_ERROR_UNKNOWN_METHOD, "not implemented");
}

DBusHandlerResult handle(DBusConnection *c, DBusMessage *m, void *data)
{
    if (dbus_message_get_type(m) != DBUS_MESSAGE_TYPE_METHOD_CALL)
        return DBUS_HANDLER_RESULT_NOT_YET_HANDLED;
    const std::optional<Target> t = targetOf(*static_cast<State *>(data), dbus_message_get_path(m));
    const char *iface = dbus_message_get_interface(m);
    const char *member = dbus_message_get_member(m);
    DBusMessage *out = t ? answer(*t, m, iface ? iface : "", member ? member : "")
                         : dbus_message_new_error(m, DBUS_ERROR_UNKNOWN_OBJECT, "no such accessible (gone)");
    dbus_connection_send(c, out, nullptr);
    dbus_message_unref(out);
    return DBUS_HANDLER_RESULT_HANDLED;
}

// The accessibility bus's address from the session bus (org.a11y.Bus.GetAddress).
std::string a11yBusAddress(const std::string &sessionAddress)
{
    DBusConnection *session = sessionAddress.empty() ? dbus_bus_get_private(DBUS_BUS_SESSION, nullptr)
                                                     : dbus_connection_open_private(sessionAddress.c_str(), nullptr);
    if (!session)
        return {};
    std::string address;
    if (sessionAddress.empty() || dbus_bus_register(session, nullptr)) {
        dbus_connection_set_exit_on_disconnect(session, false);
        DBusMessage *call = dbus_message_new_method_call("org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress");
        DBusMessage *r = dbus_connection_send_with_reply_and_block(session, call, 3000, nullptr);
        dbus_message_unref(call);
        const char *a = nullptr;
        if (r && dbus_message_get_args(r, nullptr, DBUS_TYPE_STRING, &a, DBUS_TYPE_INVALID) && a)
            address = a;
        if (r)
            dbus_message_unref(r);
    }
    dbus_connection_close(session);
    dbus_connection_unref(session);
    return address;
}

} // namespace

namespace {

// The registry's answer to Socket.Embed of the application's root: the desktop's root (its bus
// name, its path); nullopt without a registry.
std::optional<std::pair<std::string, std::string>> embed(DBusConnection *bus, const std::string &busName)
{
    DBusMessage *call = dbus_message_new_method_call("org.a11y.atspi.Registry", "/org/a11y/atspi/accessible/root",
                                                     "org.a11y.atspi.Socket", "Embed");
    DBusMessageIter it;
    dbus_message_iter_init_append(call, &it);
    appendRef(it, busName, kAtspiRoot);
    DBusMessage *r = dbus_connection_send_with_reply_and_block(bus, call, 3000, nullptr);
    dbus_message_unref(call);
    std::optional<std::pair<std::string, std::string>> parent;
    DBusMessageIter ri, st;
    if (r && dbus_message_iter_init(r, &ri) && dbus_message_iter_get_arg_type(&ri) == DBUS_TYPE_STRUCT) {
        dbus_message_iter_recurse(&ri, &st);
        const char *name = nullptr;
        const char *path = nullptr;
        dbus_message_iter_get_basic(&st, &name);
        dbus_message_iter_next(&st);
        dbus_message_iter_get_basic(&st, &path);
        parent.emplace(name ? name : "", path ? path : "");
    }
    if (r)
        dbus_message_unref(r);
    return parent;
}

} // namespace

AtspiBridge::AtspiBridge() : m(std::make_unique<State>()) { }

std::unique_ptr<AtspiBridge> AtspiBridge::connect(const std::string &appName, const std::string &sessionAddress)
{
    const std::string address = a11yBusAddress(sessionAddress);
    DBusConnection *bus = address.empty() ? nullptr : dbus_connection_open_private(address.c_str(), nullptr);
    if (!bus)
        return nullptr;
    if (!dbus_bus_register(bus, nullptr)) {
        dbus_connection_close(bus);
        dbus_connection_unref(bus);
        return nullptr;
    }
    dbus_connection_set_exit_on_disconnect(bus, false);
    std::unique_ptr<AtspiBridge> b(new AtspiBridge);
    State &s = *b->m;
    s.bus = bus;
    s.appName = appName;
    s.busName = dbus_bus_get_unique_name(bus);
    static const DBusObjectPathVTable vtable{nullptr, handle, nullptr, nullptr, nullptr, nullptr};
    dbus_connection_register_fallback(bus, "/org/a11y/atspi/accessible", &vtable, &s);
    // The registry embeds the application's root (its answer: the desktop's root, our parent).
    if (const std::optional<std::pair<std::string, std::string>> parent = embed(bus, s.busName))
        std::tie(s.parentName, s.parentPath) = *parent;
    // (No registry to embed it: nobody would find the application.)
    return s.parentName.empty() ? nullptr : std::move(b);
}

AtspiBridge::~AtspiBridge()
{
    dbus_connection_close(m->bus);
    dbus_connection_unref(m->bus);
}

void AtspiBridge::expose(PlatformWindow &host, Window &window)
{
    m->windows.push_back({&host, &window});
    window.setAccessibilityEnabled(true);
}

void AtspiBridge::unexpose(Window &window)
{
    const int i = m->indexOf(window);
    if (i >= 0)
        m->windows[std::size_t(i)] = {};
}

int AtspiBridge::fd() const
{
    int fd = -1;
    dbus_connection_get_unix_fd(m->bus, &fd);
    return fd;
}

void AtspiBridge::dispatch()
{
    dbus_connection_read_write(m->bus, 0);
    while (dbus_connection_dispatch(m->bus) == DBUS_DISPATCH_DATA_REMAINS) { }
    dbus_connection_flush(m->bus);
}

namespace {

// An org.a11y.atspi.Event.Object signal from a node: (kind, detail1, detail2, value, properties).
void emit(DBusConnection *bus, const std::string &path, const char *iface, const char *member, std::string_view kind,
          int detail1, int detail2)
{
    DBusMessage *sig = dbus_message_new_signal(path.c_str(), iface, member);
    DBusMessageIter it, a;
    dbus_message_iter_init_append(sig, &it);
    appendString(it, kind);
    appendInt(it, detail1);
    appendInt(it, detail2);
    appendVariant(it, "i", [](DBusMessageIter &v) { appendInt(v, 0); });
    dbus_message_iter_open_container(&it, DBUS_TYPE_ARRAY, "{sv}", &a);
    dbus_message_iter_close_container(&it, &a);
    dbus_connection_send(bus, sig, nullptr);
    dbus_message_unref(sig);
}

} // namespace

void AtspiBridge::changed(PlatformWindow &host, const std::vector<AccessibilityEvent> &events)
{
    const int w = m->indexOfHost(host);
    if (w < 0)
        return;
    const AccessibilityTree &tree = m->windows[std::size_t(w)].window->accessibilityTree();
    for (const AccessibilityEvent &e : events)
        for (const AtspiSignal &sig : atspiSignals(e, tree))
            emit(m->bus, atspiPath(w, sig.node), sig.iface, sig.member, sig.kind, sig.detail1, 0);
    dbus_connection_flush(m->bus);
}

} // namespace brulion::atrament::freedesktop
