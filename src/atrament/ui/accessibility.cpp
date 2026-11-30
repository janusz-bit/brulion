#include "ui/accessibility.h"

#include "base/hash.h"
#include "text/textlayout.h"

#include <algorithm>
#include <array>
#include <cstdio>

namespace brulion::atrament {

bool takesNameFromContent(Role role)
{
    switch (role) {
    case Role::Button:
    case Role::CheckBox:
    case Role::RadioButton:
    case Role::Switch:
    case Role::Link:
    case Role::Heading:
    case Role::ListItem:
    case Role::Tab:
    case Role::MenuItem:
    case Role::Cell:
    case Role::ColumnHeader: return true;
    default: return false;
    }
}

std::u16string_view roleName(Role role)
{
    switch (role) {
    case Role::None: return u"none";
    case Role::Window: return u"window";
    case Role::Group: return u"group";
    case Role::Button: return u"button";
    case Role::CheckBox: return u"checkBox";
    case Role::RadioButton: return u"radioButton";
    case Role::Switch: return u"switch";
    case Role::Link: return u"link";
    case Role::Text: return u"text";
    case Role::Heading: return u"heading";
    case Role::TextInput: return u"textInput";
    case Role::List: return u"list";
    case Role::ListItem: return u"listItem";
    case Role::Image: return u"image";
    case Role::ScrollView: return u"scrollView";
    case Role::TabList: return u"tabList";
    case Role::Tab: return u"tab";
    case Role::MenuItem: return u"menuItem";
    case Role::Separator: return u"separator";
    case Role::ProgressBar: return u"progressBar";
    case Role::Slider: return u"slider";
    case Role::Dialog: return u"dialog";
    case Role::Table: return u"table";
    case Role::Row: return u"row";
    case Role::Cell: return u"cell";
    case Role::ColumnHeader: return u"columnHeader";
    }
    return u"?";
}

// --- the tree

void AccessibilityTree::clear()
{
    m_nodes.clear();
    m_children.clear();
    m_byId.clear();
    m_focused = -1;
}

AccessibilityNode *AccessibilityTree::add(AccessibilityNode *node, int parent)
{
    node->treeIndex = int(m_nodes.size());
    node->parent = parent;
    if (AccessibilityNode *p = parent >= 0 ? m_nodes[std::size_t(parent)] : nullptr) {
        node->indexInParent = p->childCount++;
        node->scrollAncestor = p->scrolls ? p->treeIndex : p->scrollAncestor;
    }
    m_nodes.push_back(node);
    return node;
}

void AccessibilityTree::finish()
{
    // Children in one list, each node's together (the nodes are in pre-order, so a parent's
    // children come in their order).
    m_children.assign(m_nodes.size(), 0);
    int offset = 0;
    for (AccessibilityNode *n : m_nodes) {
        n->childOffset = offset;
        offset += n->childCount;
    }
    for (AccessibilityNode *n : m_nodes) {
        if (n->parent >= 0) {
            const AccessibilityNode *p = m_nodes[std::size_t(n->parent)];
            m_children[std::size_t(p->childOffset + n->indexInParent)] = n->treeIndex;
        }
    }
    m_children.resize(std::size_t(offset));

    // Ids are unique: a second node with an id (an element painted twice) gets one made from it
    // and its rank, so it still stays the same across frames.
    m_byId.clear();
    m_byId.reserve(m_nodes.size());
    for (const AccessibilityNode *n : m_nodes)
        m_byId.emplace_back(n->id, n->treeIndex);
    std::sort(m_byId.begin(), m_byId.end());
    bool renamed = false;
    for (std::size_t i = 0; i < m_byId.size();) {
        std::size_t j = i + 1;
        for (; j < m_byId.size() && m_byId[j].first == m_byId[i].first; ++j) {
            AccessibilityNode *n = m_nodes[std::size_t(m_byId[j].second)];
            n->id = hashCombine(n->id, j - i) | 1;
            m_byId[j].first = n->id;
            renamed = true;
        }
        i = j;
    }
    if (renamed)
        std::sort(m_byId.begin(), m_byId.end());

    m_focused = -1;
    for (const AccessibilityNode *n : m_nodes) {
        if (n->states.focused)
            m_focused = n->treeIndex; // the deepest: an inner element tracking the same focus
    }
}

namespace {

TextAttributes attributesOf(const AccessibilityNode &node, const FontCollection &fonts, const LaidOutRun &run)
{
    TextAttributes a;
    a.range = {run.start, run.end};
    a.fontSize = run.fontSize;
    if (run.face != kNoFace) {
        const FaceInfo &face = fonts.faceInfo(run.face);
        a.family = face.family;
        a.weight = face.weight;
        a.style = face.style;
    }
    static const TextPaintStyle kDefault;
    const std::span<const TextPaintStyle> styles = node.textStyles;
    const TextPaintStyle &paint =
            styles.empty() ? kDefault : styles[std::min<std::size_t>(run.styleIndex, styles.size() - 1)];
    a.color = paint.color;
    a.underline = paint.underline.has_value();
    a.strikethrough = paint.strikethrough;
    return a;
}

bool sameLook(const TextAttributes &a, const TextAttributes &b)
{
    return a.family == b.family && a.fontSize == b.fontSize && a.weight == b.weight && a.style == b.style
           && a.color == b.color && a.underline == b.underline && a.strikethrough == b.strikethrough;
}

} // namespace

TextAttributes textAttributesAt(const AccessibilityNode &node, const FontCollection &fonts, int offset)
{
    if (!node.textLayout || node.textLayout->runs().empty())
        return {};
    const std::vector<LaidOutRun> &runs = node.textLayout->runs();
    const int at = std::clamp(offset, 0, std::max(0, runs.back().end - 1));
    const auto found =
            std::upper_bound(runs.begin(), runs.end(), at, [](int o, const LaidOutRun &run) { return o < run.end; });
    const std::size_t index = std::size_t(std::min(found, runs.end() - 1) - runs.begin());
    TextAttributes a = attributesOf(node, fonts, runs[index]);
    // The neighbouring runs of the same look are one range (a span that changes nothing a screen
    // reader hears, a link's run, a fallback face of the same family).
    for (std::size_t k = index; k > 0 && sameLook(a, attributesOf(node, fonts, runs[k - 1])); --k)
        a.range.start = runs[k - 1].start;
    for (std::size_t k = index + 1; k < runs.size() && sameLook(a, attributesOf(node, fonts, runs[k])); ++k)
        a.range.end = runs[k].end;
    return a;
}

const AccessibilityNode *AccessibilityTree::find(AccessNodeId id) const
{
    auto it = std::lower_bound(m_byId.begin(), m_byId.end(), std::pair<AccessNodeId, int>(id, -1));
    if (it == m_byId.end() || it->first != id)
        return nullptr;
    return m_nodes[std::size_t(it->second)];
}

std::span<const int> AccessibilityTree::childIndexes(const AccessibilityNode &n) const
{
    if (n.childCount == 0 || std::size_t(n.childOffset + n.childCount) > m_children.size())
        return {};
    return std::span<const int>(m_children).subspan(std::size_t(n.childOffset), std::size_t(n.childCount));
}

const AccessibilityNode *AccessibilityTree::child(const AccessibilityNode &n, int i) const
{
    const std::span<const int> c = childIndexes(n);
    return i >= 0 && std::size_t(i) < c.size() ? m_nodes[std::size_t(c[std::size_t(i)])] : nullptr;
}

const AccessibilityNode *AccessibilityTree::focused() const
{
    return node(m_focused);
}

const AccessibilityNode *AccessibilityTree::hitTest(Point p) const
{
    const AccessibilityNode *at = root();
    if (!at || !at->bounds.contains(p))
        return nullptr;
    for (;;) {
        const AccessibilityNode *next = nullptr;
        const std::span<const int> c = childIndexes(*at);
        for (std::size_t i = c.size(); i-- > 0;) { // painted last: on top
            const AccessibilityNode *n = m_nodes[std::size_t(c[i])];
            if (n->bounds.contains(p) && !n->states.offscreen) {
                next = n;
                break;
            }
        }
        if (!next)
            return at;
        at = next;
    }
}

namespace {

// Line breaks as \n: one node per line.
void appendEscaped(std::u16string &out, std::u16string_view s)
{
    for (char16_t c : s) {
        if (c == u'\n')
            out += u"\\n";
        else
            out += c;
    }
}

void appendAscii(std::u16string &out, const char *s)
{
    while (*s)
        out += char16_t(*s++);
}

void appendNumber(std::u16string &out, double v)
{
    char buf[32];
    std::snprintf(buf, sizeof buf, "%g", v);
    appendAscii(out, buf);
}

// `before`, the text and `after` (nothing for no text).
void appendField(std::u16string &out, std::u16string_view before, std::u16string_view text, std::u16string_view after)
{
    if (text.empty())
        return;
    out += before;
    appendEscaped(out, text);
    out += after;
}

// A live region's politeness (not Off).
std::u16string_view liveName(Live live)
{
    return live == Live::Assertive ? u"assertive" : u"polite";
}

// What it says: `heading 1 "Notatki" = "…" = 40 valueText="40 %" (description) paneTitle="…"`.
void appendTexts(std::u16string &out, const AccessibilityNode &n)
{
    if (n.level > 0) {
        out += u' ';
        appendNumber(out, n.level);
    }
    appendField(out, u" \"", n.name, u"\"");
    appendField(out, u" = \"", n.value, u"\"");
    if (n.hasRange) {
        out += u" = ";
        appendNumber(out, n.range.value);
    }
    appendField(out, u" valueText=\"", n.valueText, u"\"");
    appendField(out, u" (", n.description, u")");
    appendField(out, u" paneTitle=\"", n.paneTitle, u"\"");
}

// Where it is among rows (` #3 of 1000`) and whether it is live (` live=polite`).
void appendPlace(std::u16string &out, const AccessibilityNode &n)
{
    if (n.rowIndex >= 0) {
        out += u" #";
        appendNumber(out, double(n.rowIndex));
    }
    if (n.rowCount >= 0) {
        out += u" of ";
        appendNumber(out, double(n.rowCount));
    }
    if (n.live != Live::Off) {
        out += u" live=";
        out += liveName(n.live);
    }
}

// The states a dump lists, in its order.
auto stateFlags(const AccessibilityStates &s)
{
    return std::to_array<std::pair<bool, const char *>>({
            {s.focusable, "focusable"},
            {s.focused, "focused"},
            {s.selected, "selected"},
            {s.checkable && !s.checked && !s.mixed, "unchecked"},
            {s.checked, "checked"},
            {s.mixed, "mixed"},
            {s.disabled, "disabled"},
            {s.expandable && s.expanded, "expanded"},
            {s.expandable && !s.expanded, "collapsed"},
            {s.editable, "editable"},
            {s.multiline, "multiline"},
            {s.password, "password"},
            {s.offscreen, "offscreen"},
    });
}

// ` [focusable, editable]` (nothing for none).
void appendStates(std::u16string &out, const AccessibilityStates &s)
{
    bool first = true;
    for (const auto &[on, label] : stateFlags(s)) {
        if (!on)
            continue;
        out += first ? u" [" : u", ";
        appendAscii(out, label);
        first = false;
    }
    if (!first)
        out += u']';
}

// Words after the others, a space between.
void appendSpoken(std::u16string &out, std::u16string_view s)
{
    if (s.empty())
        return;
    if (!out.empty())
        out += u' ';
    out += s;
}

void appendSpokenTree(const AccessibilityTree &tree, const AccessibilityNode &n, std::u16string &out)
{
    appendSpoken(out, n.name);
    appendSpoken(out, n.valueText.empty() ? n.value : n.valueText);
    for (const int c : tree.childIndexes(n))
        appendSpokenTree(tree, *tree.node(c), out);
}

} // namespace

std::u16string AccessibilityTree::dump() const
{
    std::u16string out;
    for (const AccessibilityNode *n : m_nodes) {
        int depth = 0;
        for (int p = n->parent; p >= 0; p = m_nodes[std::size_t(p)]->parent)
            ++depth;
        out.append(std::size_t(depth) * 2, u' ');
        out += roleName(n->role);
        appendTexts(out, *n);
        appendPlace(out, *n);
        appendStates(out, n->states);
        out += u'\n';
    }
    return out;
}

std::u16string spokenText(const AccessibilityTree &tree, const AccessibilityNode &node)
{
    std::u16string out;
    appendSpokenTree(tree, node, out);
    return out;
}

// --- differences between frames

namespace {

using Type = AccessibilityEvent::Type;

AccessibilityStates changedStates(const AccessibilityStates &a, const AccessibilityStates &b)
{
    AccessibilityStates c;
    c.focusable = a.focusable != b.focusable;
    c.selectable = a.selectable != b.selectable;
    c.selected = a.selected != b.selected;
    c.checkable = a.checkable != b.checkable;
    c.checked = a.checked != b.checked;
    c.mixed = a.mixed != b.mixed;
    c.disabled = a.disabled != b.disabled;
    c.expandable = a.expandable != b.expandable;
    c.expanded = a.expanded != b.expanded;
    c.editable = a.editable != b.editable;
    c.multiline = a.multiline != b.multiline;
    c.password = a.password != b.password;
    c.offscreen = a.offscreen != b.offscreen;
    // Focus is reported as its own event.
    return c;
}

AccessibilityEvent makeEvent(AccessibilityEvent::Type type, AccessNodeId node, AccessNodeId parent = 0)
{
    AccessibilityEvent e{type, node, parent, {}, {}};
    return e;
}

bool sameChildren(const AccessibilityTree &before, const AccessibilityNode &a, const AccessibilityTree &after,
                  const AccessibilityNode &b)
{
    if (a.childCount != b.childCount)
        return false;
    const std::span<const int> ca = before.childIndexes(a);
    const std::span<const int> cb = after.childIndexes(b);
    for (std::size_t i = 0; i < ca.size(); ++i) {
        if (before.node(ca[i])->id != after.node(cb[i])->id)
            return false;
    }
    return true;
}

bool valueChanged(const AccessibilityNode &a, const AccessibilityNode &b)
{
    return a.value != b.value || a.valueText != b.valueText || a.hasRange != b.hasRange || !(a.range == b.range);
}

bool selectionChanged(const AccessibilityNode &a, const AccessibilityNode &b)
{
    return b.role == Role::TextInput
           && (a.selection.anchor != b.selection.anchor || a.selection.focus != b.selection.focus);
}

// What a node there before says differently: its role, name, description, value, selection.
void diffTexts(const AccessibilityNode &a, const AccessibilityNode &b, std::vector<AccessibilityEvent> &events)
{
    if (a.role != b.role)
        events.push_back(makeEvent(Type::RoleChanged, b.id));
    if (a.name != b.name)
        events.push_back(makeEvent(Type::NameChanged, b.id));
    if (a.description != b.description)
        events.push_back(makeEvent(Type::DescriptionChanged, b.id));
    if (valueChanged(a, b)) {
        AccessibilityEvent e = makeEvent(Type::ValueChanged, b.id);
        e.oldText = a.value;
        events.push_back(e);
    }
    if (selectionChanged(a, b))
        events.push_back(makeEvent(Type::SelectionChanged, b.id));
}

// Its states, scrolling, place (the focused node's) and children.
void diffLayout(const AccessibilityTree &before, const AccessibilityNode &a, const AccessibilityTree &after,
                const AccessibilityNode &b, std::vector<AccessibilityEvent> &events)
{
    const AccessibilityStates changed = changedStates(a.states, b.states);
    if (!(changed == AccessibilityStates{})) {
        AccessibilityEvent e = makeEvent(Type::StateChanged, b.id);
        e.changed = changed;
        events.push_back(e);
    }
    if (b.scrolls && !(a.scrollOffset == b.scrollOffset))
        events.push_back(makeEvent(Type::ScrollChanged, b.id));
    if (b.states.focused && !(a.bounds == b.bounds))
        events.push_back(makeEvent(Type::BoundsChanged, b.id));
    if (!sameChildren(before, a, after, b))
        events.push_back(makeEvent(Type::ChildrenChanged, b.id));
}

// A new tree: read it all, from where the focus is.
void resetEvents(const AccessibilityTree &after, std::vector<AccessibilityEvent> &events)
{
    events.push_back(makeEvent(Type::TreeReset, after.root()->id));
    if (const AccessibilityNode *f = after.focused())
        events.push_back(makeEvent(Type::Focus, f->id));
}

// What went: the topmost node of each removed part.
void removedEvents(const AccessibilityTree &before, const AccessibilityTree &after,
                   std::vector<AccessibilityEvent> &events)
{
    for (const AccessibilityNode *a : before.nodes()) {
        if (after.find(a->id))
            continue;
        const AccessibilityNode *p = before.parentOf(*a);
        if (p && after.find(p->id))
            events.push_back(makeEvent(Type::Removed, a->id, p->id));
    }
}

// A new node: told when its parent was there (the topmost of what came).
void addedEvent(const AccessibilityTree &before, const AccessibilityTree &after, const AccessibilityNode &b,
                std::vector<AccessibilityEvent> &events)
{
    const AccessibilityNode *p = after.parentOf(b);
    if (p && before.find(p->id))
        events.push_back(makeEvent(Type::Added, b.id, p->id));
}

// A pane's title new (`a`: the node before, if it was there) or another.
bool paneAppeared(const AccessibilityNode *a, const AccessibilityNode &b)
{
    return !b.paneTitle.empty() && (!a || a->paneTitle != b.paneTitle);
}

// A live region (live before too) that says something else now, and something.
bool liveChanged(const AccessibilityTree &before, const AccessibilityNode *a, const AccessibilityTree &after,
                 const AccessibilityNode &b)
{
    if (b.live == Live::Off || !a || a->live == Live::Off)
        return false;
    const std::u16string now = spokenText(after, b);
    return !now.empty() && now != spokenText(before, *a);
}

void focusEvent(const AccessibilityTree &before, const AccessibilityTree &after,
                std::vector<AccessibilityEvent> &events)
{
    const AccessibilityNode *fa = before.focused();
    const AccessibilityNode *fb = after.focused();
    const AccessNodeId to = fb ? fb->id : 0;
    if ((fa ? fa->id : 0) != to)
        events.push_back(makeEvent(Type::Focus, to));
}

} // namespace

void diffAccessibilityTrees(const AccessibilityTree &before, const AccessibilityTree &after,
                            std::vector<AccessibilityEvent> &events)
{
    events.clear();
    if (after.isEmpty())
        return;
    if (before.isEmpty()) {
        resetEvents(after, events);
        return;
    }
    removedEvents(before, after, events);
    for (const AccessibilityNode *b : after.nodes()) {
        const AccessibilityNode *a = before.find(b->id);
        if (a) {
            diffTexts(*a, *b, events);
            diffLayout(before, *a, after, *b, events);
        } else {
            addedEvent(before, after, *b, events);
        }
        if (paneAppeared(a, *b))
            events.push_back(makeEvent(Type::PaneChanged, b->id));
        if (liveChanged(before, a, after, *b))
            events.push_back(makeEvent(Type::LiveChanged, b->id));
    }
    focusEvent(before, after, events);
}

} // namespace brulion::atrament
