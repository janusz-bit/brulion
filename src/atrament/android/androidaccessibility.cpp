#include "android/androidaccessibility.h"

namespace brulion::atrament::droid {

namespace {

const char16_t *classOf(Role role)
{
    switch (role) {
    case Role::Button:
    case Role::MenuItem: return u"android.widget.Button";
    case Role::CheckBox: return u"android.widget.CheckBox";
    case Role::RadioButton: return u"android.widget.RadioButton";
    case Role::Switch: return u"android.widget.Switch";
    case Role::Link:
    case Role::Text:
    case Role::Heading: return u"android.widget.TextView";
    case Role::TextInput: return u"android.widget.EditText";
    case Role::List: return u"android.widget.ListView";
    case Role::Image: return u"android.widget.ImageView";
    case Role::ScrollView: return u"android.widget.ScrollView";
    case Role::TabList: return u"android.widget.TabWidget";
    case Role::Tab: return u"android.app.ActionBar$Tab";
    case Role::ProgressBar: return u"android.widget.ProgressBar";
    case Role::Slider: return u"android.widget.SeekBar";
    case Role::Dialog: return u"android.app.Dialog";
    case Role::Table: return u"android.widget.GridView";
    default: return u"android.view.View";
    }
}

// Roles whose name is their text (TalkBack reads a button's text, then "button").
bool namedByText(Role role)
{
    switch (role) {
    case Role::Button:
    case Role::MenuItem:
    case Role::CheckBox:
    case Role::RadioButton:
    case Role::Switch:
    case Role::Link:
    case Role::Text:
    case Role::Heading:
    case Role::Tab: return true;
    default: return false;
    }
}

int idFor(const AccessibilityTree &tree, VirtualIds &ids, AccessNodeId node)
{
    return ids.idOf(node, tree.root() && tree.root()->id == node);
}

void addActions(const AccessibilityNode &node, NodeInfo &i)
{
    const auto has = [&](AccessibilityAction a) { return (node.actions & actionBit(a)) != 0; };
    if (has(AccessibilityAction::Click))
        i.actions.push_back(a11y::ActionClick);
    if (has(AccessibilityAction::Focus))
        i.actions.push_back(node.states.focused ? a11y::ActionClearFocus : a11y::ActionFocus);
    if (has(AccessibilityAction::ScrollForward) || has(AccessibilityAction::Increment))
        i.actions.push_back(a11y::ActionScrollForward);
    if (has(AccessibilityAction::ScrollBackward) || has(AccessibilityAction::Decrement))
        i.actions.push_back(a11y::ActionScrollBackward);
    if (has(AccessibilityAction::ScrollIntoView))
        i.actions.push_back(a11y::ActionShowOnScreen);
    if (has(AccessibilityAction::SetValue))
        i.actions.push_back(node.hasRange ? a11y::ActionSetProgress : a11y::ActionSetText);
    if (has(AccessibilityAction::SetSelection))
        i.actions.push_back(a11y::ActionSetSelection);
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

NodeInfo nodeInfo(const AccessibilityTree &tree, const AccessibilityNode &node, float density, VirtualIds &ids)
{
    NodeInfo i;
    i.id = idFor(tree, ids, node.id);
    if (const AccessibilityNode *parent = tree.parentOf(node))
        i.parent = idFor(tree, ids, parent->id);
    for (const int child : tree.childIndexes(node))
        i.children.push_back(idFor(tree, ids, tree.node(child)->id));
    i.className = classOf(node.role);
    if (node.role == Role::TextInput) {
        i.text = node.value;
        i.hint = node.name;
        const Range sel = node.selection.range();
        i.selectionStart = sel.start;
        i.selectionEnd = sel.end;
    } else if (namedByText(node.role)) {
        i.text = node.name;
    } else {
        i.contentDescription = node.name;
    }
    i.tooltip = node.description;
    i.bounds = node.bounds.scaled(density);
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
    i.visible = !s.offscreen;
    addActions(node, i);
    if (node.hasRange) {
        i.hasRange = true;
        i.rangeMin = node.range.min;
        i.rangeMax = node.range.max;
        i.rangeCurrent = node.range.value;
    }
    if (node.role == Role::List)
        i.rowCount = int(node.rowCount);
    if (node.role == Role::ListItem)
        i.rowIndex = int(node.rowIndex);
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

std::vector<AndroidEvent> androidEvents(const std::vector<AccessibilityEvent> &events, const AccessibilityTree &tree,
                                        VirtualIds &ids)
{
    using T = AccessibilityEvent::Type;
    std::vector<AndroidEvent> out;
    const auto changed = [&](AccessNodeId node, int types) {
        out.push_back({a11y::EventWindowContentChanged, idFor(tree, ids, node), types});
    };
    for (const AccessibilityEvent &e : events) {
        switch (e.type) {
        case T::Focus:
            if (e.node != 0)
                out.push_back({a11y::EventViewFocused, idFor(tree, ids, e.node), 0});
            break;
        case T::ValueChanged: {
            const AccessibilityNode *n = tree.find(e.node);
            if (n && n->role == Role::TextInput)
                out.push_back({a11y::EventViewTextChanged, idFor(tree, ids, e.node), 0});
            else
                changed(e.node, a11y::ChangeStateDescription);
            break;
        }
        case T::SelectionChanged:
            out.push_back({a11y::EventViewTextSelectionChanged, idFor(tree, ids, e.node), 0});
            break;
        case T::StateChanged: changed(e.node, a11y::ChangeStateDescription); break;
        case T::NameChanged:
        case T::DescriptionChanged: changed(e.node, a11y::ChangeText | a11y::ChangeContentDescription); break;
        case T::ScrollChanged: out.push_back({a11y::EventViewScrolled, idFor(tree, ids, e.node), 0}); break;
        case T::Added: changed(e.parent, a11y::ChangeSubtree); break;
        case T::Removed:
            ids.forget(e.node);
            changed(e.parent, a11y::ChangeSubtree);
            break;
        case T::ChildrenChanged: changed(e.node, a11y::ChangeSubtree); break;
        case T::TreeReset: out.push_back({a11y::EventWindowContentChanged, a11y::HostId, a11y::ChangeSubtree}); break;
        case T::RoleChanged:
        case T::BoundsChanged: changed(e.node, a11y::ChangeUndefined); break;
        }
    }
    return out;
}

} // namespace brulion::atrament::droid
