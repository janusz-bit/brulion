#include "android/androidaccessibility.h"

#include <algorithm>

namespace brulion::atrament::droid {

namespace {

// A role's Android class, and whether its name is its text (TalkBack reads a button's text, then
// "button"); a role not listed is a plain View named by its content description.
struct RoleClass {
    Role role;
    const char16_t *className;
    bool namedByText;
};
constexpr RoleClass kRoleClasses[] = {
        {Role::Button, u"android.widget.Button", true},
        {Role::MenuItem, u"android.widget.Button", true},
        {Role::CheckBox, u"android.widget.CheckBox", true},
        {Role::RadioButton, u"android.widget.RadioButton", true},
        {Role::Switch, u"android.widget.Switch", true},
        {Role::Link, u"android.widget.TextView", true},
        {Role::Text, u"android.widget.TextView", true},
        {Role::Heading, u"android.widget.TextView", true},
        {Role::Tab, u"android.app.ActionBar$Tab", true},
        {Role::TextInput, u"android.widget.EditText", false},
        {Role::List, u"android.widget.ListView", false},
        {Role::Image, u"android.widget.ImageView", false},
        {Role::ScrollView, u"android.widget.ScrollView", false},
        {Role::TabList, u"android.widget.TabWidget", false},
        {Role::ProgressBar, u"android.widget.ProgressBar", false},
        {Role::Slider, u"android.widget.SeekBar", false},
        {Role::Dialog, u"android.app.Dialog", false},
        {Role::Table, u"android.widget.GridView", false},
};
constexpr RoleClass kPlainView{Role::None, u"android.view.View", false};

const RoleClass &classOf(Role role)
{
    for (const RoleClass &c : kRoleClasses)
        if (c.role == role)
            return c;
    return kPlainView;
}

int idFor(const AccessibilityTree &tree, VirtualIds &ids, AccessNodeId node)
{
    return ids.idOf(node, tree.root() && tree.root()->id == node);
}

// Atrament's actions that are one Android action each (Increment and Decrement as a scroll: a
// slider's step, as SeekBar's).
struct ActionPair {
    AccessibilityAction action;
    int android;
};
constexpr ActionPair kActions[] = {
        {AccessibilityAction::Click, a11y::ActionClick},
        {AccessibilityAction::ScrollForward, a11y::ActionScrollForward},
        {AccessibilityAction::Increment, a11y::ActionScrollForward},
        {AccessibilityAction::ScrollBackward, a11y::ActionScrollBackward},
        {AccessibilityAction::Decrement, a11y::ActionScrollBackward},
        {AccessibilityAction::ScrollIntoView, a11y::ActionShowOnScreen},
        {AccessibilityAction::SetSelection, a11y::ActionSetSelection},
};

void addActions(const AccessibilityNode &node, NodeInfo &i)
{
    const auto has = [&](AccessibilityAction a) { return (node.actions & actionBit(a)) != 0; };
    for (const ActionPair &p : kActions)
        if (has(p.action) && std::ranges::find(i.actions, p.android) == i.actions.end())
            i.actions.push_back(p.android);
    if (has(AccessibilityAction::Focus))
        i.actions.push_back(node.states.focused ? a11y::ActionClearFocus : a11y::ActionFocus);
    if (has(AccessibilityAction::SetValue))
        i.actions.push_back(node.hasRange ? a11y::ActionSetProgress : a11y::ActionSetText);
}

// The node's bounds cut by every scrolling area around it: what is scrolled away is not where a
// finger exploring by touch finds it (empty when nothing of it is shown).
Rect clippedBounds(const AccessibilityTree &tree, const AccessibilityNode &node)
{
    Rect r = node.bounds;
    for (const AccessibilityNode *s = tree.node(node.scrollAncestor); s; s = tree.node(s->scrollAncestor)) {
        if (!r.intersects(s->scrollViewport))
            return Rect{{r.left(), std::clamp(r.top(), s->scrollViewport.top(), s->scrollViewport.bottom())}, {}};
        r = r.intersected(s->scrollViewport);
    }
    return r;
}

// A tab list's tabs as one row of columns, a tab's place in it ("tab 2 of 4").
void addCollectionInfo(const AccessibilityTree &tree, const AccessibilityNode &node, NodeInfo &i)
{
    const auto tabsOf = [&](const AccessibilityNode &list) {
        std::vector<const AccessibilityNode *> tabs;
        for (const int c : tree.childIndexes(list))
            if (tree.node(c)->role == Role::Tab)
                tabs.push_back(tree.node(c));
        return tabs;
    };
    if (node.role == Role::TabList)
        i.columnCount = int(tabsOf(node).size());
    const AccessibilityNode *parent = tree.parentOf(node);
    if (node.role == Role::Tab && parent && parent->role == Role::TabList) {
        const auto tabs = tabsOf(*parent);
        i.columnIndex = int(std::ranges::find(tabs, &node) - tabs.begin());
    }
}

} // namespace

int VirtualIds::idOf(AccessNodeId node, bool isRoot)
{
    if (const auto it = m_ids.find(node); it != m_ids.end())
        return it->second;
    const int id = isRoot ? a11y::HostId : m_next++;
    m_ids.emplace(node, id);
    m_nodes[id] = node;
    return id;
}

std::optional<AccessNodeId> VirtualIds::nodeOf(int id) const
{
    const auto it = m_nodes.find(id);
    return it == m_nodes.end() ? std::nullopt : std::optional<AccessNodeId>(it->second);
}

void VirtualIds::forget(AccessNodeId node)
{
    if (const auto it = m_ids.find(node); it != m_ids.end()) {
        m_nodes.erase(it->second);
        m_ids.erase(it);
    }
}

namespace {

// What the node is called and what it says: a text input's text and its name as the hint, a
// button's or a text's name as its text, any other node's as its content description.
void addTexts(const AccessibilityNode &node, NodeInfo &i)
{
    const RoleClass &c = classOf(node.role);
    // (A press that toggles — a "like" — is read as a toggle button.)
    i.className = node.role == Role::Button && node.states.checkable ? u"android.widget.ToggleButton" : c.className;
    if (node.role == Role::TextInput) {
        i.text = node.value;
        i.hint = node.name;
        const Range sel = node.selection.range();
        i.selectionStart = sel.start;
        i.selectionEnd = sel.end;
    } else if (c.namedByText) {
        i.text = node.name;
    } else {
        i.contentDescription = node.name;
    }
    i.tooltip = node.description;
    i.paneTitle = node.paneTitle;
}

void addStates(const AccessibilityNode &node, NodeInfo &i)
{
    const AccessibilityStates &s = node.states;
    i.clickable = (node.actions & actionBit(AccessibilityAction::Click)) != 0;
    i.focusable = s.focusable;
    i.focused = s.focused;
    i.checkable = s.checkable;
    i.checked = s.checked;
    i.enabled = !s.disabled;
    i.editable = s.editable;
    i.multiline = s.multiline;
    i.password = s.password;
    i.scrollable = node.scrolls;
    i.selected = s.selected;
    i.heading = node.role == Role::Heading;
    i.visible = !s.offscreen && !i.bounds.isEmpty();
    i.liveRegion = node.live == Live::Assertive ? a11y::LiveAssertive
                   : node.live == Live::Polite  ? a11y::LivePolite
                                                : a11y::LiveNone;
}

// A slider's or progress bar's range and its value's text; a list's rows, a row's place.
void addRanges(const AccessibilityTree &tree, const AccessibilityNode &node, NodeInfo &i)
{
    if (node.hasRange) {
        i.hasRange = true;
        i.rangeMin = node.range.min;
        i.rangeMax = node.range.max;
        i.rangeCurrent = node.range.value;
        i.stateDescription = node.valueText.empty() ? node.value : node.valueText;
    }
    addCollectionInfo(tree, node, i);
    if (node.role == Role::List)
        i.rowCount = int(node.rowCount);
    if (node.role == Role::ListItem)
        i.rowIndex = int(node.rowIndex);
}

} // namespace

NodeInfo nodeInfo(const AccessibilityTree &tree, const AccessibilityNode &node, float density, VirtualIds &ids)
{
    NodeInfo i;
    i.id = idFor(tree, ids, node.id);
    if (const AccessibilityNode *parent = tree.parentOf(node))
        i.parent = idFor(tree, ids, parent->id);
    for (const int child : tree.childIndexes(node))
        i.children.push_back(idFor(tree, ids, tree.node(child)->id));
    addTexts(node, i);
    i.bounds = clippedBounds(tree, node).scaled(density);
    addStates(node, i);
    addActions(node, i);
    addRanges(tree, node, i);
    return i;
}

std::optional<AccessibilityActionRequest> actionRequest(int action, std::u16string_view text, int selectionStart,
                                                        int selectionEnd, float progress)
{
    AccessibilityActionRequest r;
    switch (action) {
    case a11y::ActionClick: r.action = AccessibilityAction::Click; return r;
    case a11y::ActionFocus: r.action = AccessibilityAction::Focus; return r;
    case a11y::ActionScrollForward: r.action = AccessibilityAction::ScrollForward; return r;
    case a11y::ActionScrollBackward: r.action = AccessibilityAction::ScrollBackward; return r;
    case a11y::ActionShowOnScreen: r.action = AccessibilityAction::ScrollIntoView; return r;
    case a11y::ActionSetText:
        r.action = AccessibilityAction::SetValue;
        r.text = text;
        return r;
    case a11y::ActionSetSelection:
        r.action = AccessibilityAction::SetSelection;
        r.range = {selectionStart, selectionEnd};
        return r;
    case a11y::ActionSetProgress:
        r.action = AccessibilityAction::SetValue;
        r.number = progress;
        return r;
    default: return std::nullopt;
    }
}

namespace {

using EventType = AccessibilityEvent::Type;

// The events that are one Android event about their node.
struct EventPair {
    EventType type;
    int android;
    int changes; // a content change's types
};
constexpr EventPair kEvents[] = {
        {EventType::SelectionChanged, a11y::EventViewTextSelectionChanged, 0},
        {EventType::ScrollChanged, a11y::EventViewScrolled, 0},
        {EventType::StateChanged, a11y::EventWindowContentChanged, a11y::ChangeStateDescription},
        {EventType::NameChanged, a11y::EventWindowContentChanged, a11y::ChangeText | a11y::ChangeContentDescription},
        {EventType::DescriptionChanged, a11y::EventWindowContentChanged,
         a11y::ChangeText | a11y::ChangeContentDescription},
        {EventType::ChildrenChanged, a11y::EventWindowContentChanged, a11y::ChangeSubtree},
        {EventType::RoleChanged, a11y::EventWindowContentChanged, a11y::ChangeUndefined},
        {EventType::BoundsChanged, a11y::EventWindowContentChanged, a11y::ChangeUndefined},
        // (A live region's change is told as its text's: Android announces a live region's changes.)
        {EventType::LiveChanged, a11y::EventWindowContentChanged, a11y::ChangeText},
        {EventType::PaneChanged, a11y::EventWindowStateChanged, a11y::ChangePaneTitle},
};

// The events about another node than their own, or about none.
std::optional<AndroidEvent> otherEvent(const AccessibilityEvent &e, const AccessibilityTree &tree, VirtualIds &ids)
{
    switch (e.type) {
    case EventType::Focus:
        if (e.node == 0)
            return std::nullopt;
        return AndroidEvent{a11y::EventViewFocused, idFor(tree, ids, e.node), 0};
    case EventType::ValueChanged: {
        const AccessibilityNode *n = tree.find(e.node);
        if (n && n->role == Role::TextInput)
            return AndroidEvent{a11y::EventViewTextChanged, idFor(tree, ids, e.node), 0};
        return AndroidEvent{a11y::EventWindowContentChanged, idFor(tree, ids, e.node), a11y::ChangeStateDescription};
    }
    case EventType::Removed: ids.forget(e.node); [[fallthrough]];
    case EventType::Added:
        return AndroidEvent{a11y::EventWindowContentChanged, idFor(tree, ids, e.parent), a11y::ChangeSubtree};
    default: // TreeReset
        return AndroidEvent{a11y::EventWindowContentChanged, a11y::HostId, a11y::ChangeSubtree};
    }
}

} // namespace

std::vector<AndroidEvent> androidEvents(const std::vector<AccessibilityEvent> &events, const AccessibilityTree &tree,
                                        VirtualIds &ids)
{
    std::vector<AndroidEvent> out;
    for (const AccessibilityEvent &e : events) {
        const auto pair = std::ranges::find(kEvents, e.type, &EventPair::type);
        if (pair != std::end(kEvents))
            out.push_back({pair->android, idFor(tree, ids, e.node), pair->changes});
        else if (const std::optional<AndroidEvent> other = otherEvent(e, tree, ids))
            out.push_back(*other);
    }
    return out;
}

} // namespace brulion::atrament::droid
