#include "ui/div.h"

#include <algorithm>
#include <cassert>
#include <cstring>

namespace brulion::atrament {

bool ScrollState::scrollBy(Point delta)
{
    const Point old = offset;
    const Point m = maxOffset();
    offset.x = std::clamp(offset.x + delta.x, 0.0f, m.x);
    offset.y = std::clamp(offset.y + delta.y, 0.0f, m.y);
    return !(old == offset);
}

void ScrollHandle::scrollToReveal(Rect rect)
{
    ScrollState &s = *m_state;
    Point o = s.offset;
    if (rect.top() < o.y)
        o.y = rect.top();
    else if (rect.bottom() > o.y + s.viewport.height)
        o.y = rect.bottom() - s.viewport.height;
    if (rect.left() < o.x)
        o.x = rect.left();
    else if (rect.right() > o.x + s.viewport.width)
        o.x = rect.right() - s.viewport.width;
    s.offset = o;
    s.scrollBy({});
}

Div::Div() = default;

std::u16string_view Div::arenaString(std::u16string_view s)
{
    Arena *arena = Arena::current();
    if (!arena || s.empty())
        return {};
    auto *p = static_cast<char16_t *>(arena->allocate(s.size() * sizeof(char16_t), alignof(char16_t)));
    std::memcpy(p, s.data(), s.size() * sizeof(char16_t));
    return { p, s.size() };
}

Div &&Div::onClick(ClickListener f) &&
{
    m_click.push_back(f);
    return std::move(*this);
}

Div &&Div::onMouseDown(MouseButton button, MouseDownListener f) &&
{
    m_mouseDown.push_back(MouseDownEntry { button, f });
    return std::move(*this);
}

Div &&Div::onMouseUp(MouseButton button, MouseUpListener f) &&
{
    m_mouseUp.push_back(MouseUpEntry { button, f });
    return std::move(*this);
}

Div &&Div::onMouseMove(MouseMoveListener f) &&
{
    m_mouseMove.push_back(f);
    return std::move(*this);
}

Div &&Div::onScrollWheel(ScrollListener f) &&
{
    m_scroll.push_back(f);
    return std::move(*this);
}

Div &&Div::onPinch(PinchListener f) &&
{
    m_pinch.push_back(f);
    return std::move(*this);
}

Div &&Div::onHover(HoverListener f) &&
{
    m_hoverListeners.push_back(f);
    return std::move(*this);
}

Div &&Div::onLongPress(LongPressListener f) &&
{
    m_longPress.push_back(f);
    return std::move(*this);
}

Div &&Div::onDragOver(Window::DragOverListener f) &&
{
    m_dragOver = f;
    return std::move(*this);
}

Div &&Div::onDrop(Window::DropListener f) &&
{
    m_drop = f;
    return std::move(*this);
}

Div &&Div::draggable(DragData data, DropActions allowed, Window::DragEndedListener ended) &&
{
    m_draggable = Arena::current()->make<Draggable>(Draggable{std::move(data), allowed, std::move(ended)});
    return std::move(*this);
}

Div &&Div::claimTouchDrag() &&
{
    m_claimTouchDrag = true;
    return std::move(*this);
}

Div &&Div::onKeyDown(KeyDownListener f) &&
{
    m_keyDown.push_back(f);
    return std::move(*this);
}

Div &&Div::captureKeyDown(KeyDownListener f) &&
{
    m_captureKeyDown.push_back(f);
    return std::move(*this);
}

Div &&Div::onKeyUp(KeyUpListener f) &&
{
    m_keyUp.push_back(f);
    return std::move(*this);
}

Div &&Div::onAction(std::u16string_view action, ActionListener f) &&
{
    m_actions.push_back(ActionEntry { arenaString(action), f });
    return std::move(*this);
}

Div &&Div::hover(StyleRefinement f) &&
{
    m_hoverStyle = f;
    return std::move(*this);
}

Div &&Div::active(StyleRefinement f) &&
{
    m_activeStyle = f;
    return std::move(*this);
}

Div &&Div::focused(StyleRefinement f) &&
{
    m_focusStyle = f;
    return std::move(*this);
}

Div &&Div::trackFocus(const FocusHandle &handle) &&
{
    m_focus = handle;
    return std::move(*this);
}

Div &&Div::keyContext(std::u16string_view context) &&
{
    m_keyContext = arenaString(context);
    return std::move(*this);
}

Div &&Div::blockMouse() &&
{
    m_blockMouse = true;
    return std::move(*this);
}

Div &&Div::trackScroll(const ScrollHandle &handle) &&
{
    m_scrollHandle = handle.shared();
    return std::move(*this);
}

Div &&Div::hideScrollbar() &&
{
    m_hideScrollbar = true;
    return std::move(*this);
}

Div::AccessibilityProps &Div::access()
{
    if (!m_access) {
        Arena *arena = Arena::current();
        assert(arena && "accessibility builders need a frame arena (Arena::current())");
        static AccessibilityProps outsideFrame; // release builds without a frame: kept, not used
        m_access = arena ? arena->make<AccessibilityProps>() : &outsideFrame;
    }
    return *m_access;
}

Div &&Div::role(Role role) &&
{
    access().role = role;
    access().hasRole = true;
    return std::move(*this);
}

Div &&Div::ariaLabel(std::u16string_view name) &&
{
    access().label = arenaString(name);
    return std::move(*this);
}

Div &&Div::ariaDescription(std::u16string_view description) &&
{
    access().description = arenaString(description);
    return std::move(*this);
}

Div &&Div::ariaValue(std::u16string_view value) &&
{
    access().value = arenaString(value);
    return std::move(*this);
}

Div &&Div::ariaValueText(std::u16string_view text) &&
{
    access().valueText = arenaString(text);
    return std::move(*this);
}

Div &&Div::ariaLive(Live live) &&
{
    access().live = live;
    return std::move(*this);
}

Div &&Div::paneTitle(std::u16string_view title) &&
{
    access().paneTitle = arenaString(title);
    return std::move(*this);
}

Div &&Div::ariaLevel(int level) &&
{
    access().level = level;
    return std::move(*this);
}

Div &&Div::ariaHidden(bool hidden) &&
{
    access().hidden = hidden;
    return std::move(*this);
}

Div &&Div::checked(bool checked) &&
{
    access().checked = checked;
    return std::move(*this);
}

Div &&Div::selected(bool selected) &&
{
    access().selected = selected;
    return std::move(*this);
}

Div &&Div::expanded(bool expanded) &&
{
    access().expanded = expanded;
    return std::move(*this);
}

Div &&Div::disabled(bool disabled) &&
{
    access().disabled = disabled;
    return std::move(*this);
}

Div &&Div::rangeValue(float value, float min, float max, float step) &&
{
    access().range = AccessibilityRange{value, min, max, step};
    return std::move(*this);
}

Div &&Div::onAccessibilityAction(AccessibilityAction action, AccessibilityListener f) &&
{
    access().actions.push_back(AccessibilityActionEntry{action, f});
    return std::move(*this);
}

Role Div::accessibilityRole() const
{
    if (m_access && m_access->hasRole)
        return m_access->role;
    if (m_access && m_access->checked)
        return Role::CheckBox;
    return interactionRole();
}

// The role of what it does and says, without a role of its own: a button with an id and a click, a
// scroll view, a group when it tracks focus or says something (a label, a value, a live region…).
Role Div::interactionRole() const
{
    if (!m_click.empty() && m_id.isValid())
        return Role::Button;
    if (isScrollable())
        return Role::ScrollView;
    if (m_focus || (m_access && m_access->describes()))
        return Role::Group;
    return Role::None;
}

bool Div::AccessibilityProps::describes() const
{
    return !label.empty() || !description.empty() || !value.empty() || !valueText.empty() || !paneTitle.empty()
           || live != Live::Off || !actions.empty() || range.has_value();
}

bool Div::accessibilityHidden() const
{
    return m_access && m_access->hidden;
}

void Div::AccessibilityProps::describeTexts(AccessibilityNode &node) const
{
    if (!label.empty()) {
        node.name = label;
        node.nameFromContent = false;
    }
    if (!description.empty())
        node.description = description;
    if (!value.empty())
        node.value = value;
    if (level > 0)
        node.level = level;
    node.valueText = valueText;
    node.paneTitle = paneTitle;
    node.live = live;
}

void Div::AccessibilityProps::describeStates(AccessibilityNode &node) const
{
    AccessibilityStates &st = node.states;
    if (checked) {
        st.checkable = true;
        st.checked = *checked;
    }
    if (selected) {
        st.selectable = true;
        st.selected = *selected;
    }
    if (expanded) {
        st.expandable = true;
        st.expanded = *expanded;
    }
    st.disabled = st.disabled || disabled;
    if (range) {
        node.hasRange = true;
        node.range = *range;
    }
    for (const AccessibilityActionEntry &e : actions)
        node.actions |= actionBit(e.action);
}

// Its focus and its click.
void Div::describeInteraction(AccessibilityNode &node, Window &window) const
{
    AccessibilityStates &st = node.states;
    if (m_focus) {
        st.focusable = true;
        st.focused = st.focused || m_focus.isFocused(window);
        node.actions |= actionBit(AccessibilityAction::Focus);
    }
    if (!m_click.empty() && !st.disabled)
        node.actions |= actionBit(AccessibilityAction::Click);
}

// A scroll view's offset, content and viewport, and its pages when there is more to see.
void Div::describeScroll(AccessibilityNode &node, Rect bounds) const
{
    const ScrollState &scroll = *m_scrollState;
    node.scrolls = true;
    node.scrollX = m_style.layout.overflowX == Overflow::Scroll;
    node.scrollY = m_style.layout.overflowY == Overflow::Scroll;
    node.scrollState = m_scrollState;
    node.scrollOffset = scroll.offset;
    node.scrollContent = scroll.content;
    node.scrollViewport = bounds.inset(m_style.layout.border);
    const Point max = scroll.maxOffset();
    if ((node.scrollY && max.y > 0) || (node.scrollX && max.x > 0))
        node.actions |= actionBit(AccessibilityAction::ScrollForward) | actionBit(AccessibilityAction::ScrollBackward);
}

AccessibilityNode *Div::describeAccessibility(Rect bounds, Window &window, bool &ownNode)
{
    // A list's row: the row's root element describes the list item instead of making a node in it.
    const bool explicitRole = m_access && m_access->hasRole;
    AccessibilityNode *node = explicitRole ? nullptr : window.adoptAccessibilityNode();
    if (!node) {
        const Role role = accessibilityRole();
        if (role == Role::None)
            return nullptr;
        // (A small pressable element's box as a press finds it: grown to the platform's minimum.)
        node = window.beginAccessibilityNode(role, isPressable() ? window.grownHitBounds(bounds) : bounds);
        if (!node)
            return nullptr;
        ownNode = true;
    }
    if (const AccessibilityProps *a = m_access) {
        a->describeTexts(*node);
        a->describeStates(*node);
    }
    describeInteraction(*node, window);
    if (m_scrollState)
        describeScroll(*node, bounds);
    Div *self = this; // in the frame arena, as the tree is
    node->handler = [self](const AccessibilityActionRequest &r, Window &w, App &app) {
        return self->performAccessibilityAction(r, w, app);
    };
    return node;
}

// A background or a border of its own drawn around what is inside.
bool Div::drawsBox() const
{
    const Style &s = m_style;
    return (s.background && !s.background->isTransparent())
           || (!s.layout.border.isZero() && !s.borderColor.isTransparent());
}

Div::AccessibilityScope Div::beginAccessibility(Rect bounds, Window &window)
{
    AccessibilityScope scope;
    if (!window.accessibilityEnabled())
        return scope;
    if (m_access && m_access->hidden) {
        scope.hidden = true;
        window.pushAccessibilityHidden();
        return scope;
    }
    const AccessibilityNode *node = describeAccessibility(bounds, window, scope.ownNode);
    // No node of its own, a box drawn around what is inside: a text field's frame, maybe.
    scope.box = !node && drawsBox();
    if (scope.box)
        window.pushAccessibilityBox(bounds);
    return scope;
}

void Div::endAccessibility(const AccessibilityScope &scope, Window &window)
{
    if (scope.box)
        window.popAccessibilityBox();
    if (scope.ownNode)
        window.endAccessibilityNode();
    if (scope.hidden)
        window.popAccessibilityHidden();
}

bool Div::performAccessibilityAction(const AccessibilityActionRequest &request, Window &window, App &app)
{
    if (m_access) {
        for (const AccessibilityActionEntry &e : m_access->actions) {
            if (e.action == request.action) {
                e.f(request, window, app);
                return true;
            }
        }
    }
    switch (request.action) {
    case AccessibilityAction::Click: {
        if (m_click.empty() || isDisabled())
            return false;
        ClickEvent click;
        click.fromAccessibility = true;
        for (const ClickListener &l : m_click)
            l(click, window, app);
        return true;
    }
    case AccessibilityAction::Focus:
        if (!m_focus)
            return false;
        window.focus(m_focus);
        return true;
    default: return false;
    }
}

bool Div::isScrollable() const
{
    return m_style.layout.overflowX == Overflow::Scroll || m_style.layout.overflowY == Overflow::Scroll;
}

bool Div::isPressable() const
{
    return !m_click.empty() && !isDisabled();
}

namespace {

// Whether any of the lists holds something.
template<class... Lists>
bool anyNonEmpty(const Lists &...lists)
{
    return (!lists.empty() || ...);
}

} // namespace

// A press's listeners: a click, a button's down or up, a long press.
bool Div::listensToPresses() const
{
    return anyNonEmpty(m_click, m_mouseDown, m_mouseUp, m_longPress);
}

// A press over it is the window's: it blocks the pointer, takes the focus, scrolls, listens to
// presses or a drag's moves, or is dragged (not an element that only follows the pointer).
bool Div::takesPresses() const
{
    return m_blockMouse || m_focus || isScrollable() || listensToPresses() || !m_mouseMove.empty() || takesDrags();
}

bool Div::listensToPointer() const
{
    return listensToPresses() || anyNonEmpty(m_mouseMove, m_scroll, m_hoverListeners, m_pinch);
}

bool Div::styledByPointer() const
{
    return m_style.cursor || m_hoverStyle || m_activeStyle;
}

bool Div::takesDrags() const
{
    return m_claimTouchDrag || m_dragOver || m_draggable;
}

bool Div::needsHitbox() const
{
    return m_blockMouse || m_focus || isScrollable() || styledByPointer() || listensToPointer() || takesDrags();
}

NodeId Div::requestLayout(Window &window, App &app)
{
    // Interaction state of the last frame refines the style before anything is laid out, so a
    // hover may change a text colour or a size (as in GPUI).
    if (m_hoverStyle || m_activeStyle || !m_click.empty() || !m_hoverListeners.empty() || !m_mouseMove.empty()) {
        m_state = &window.elementState<InteractState>();
        if (m_hoverStyle && m_state->hovered)
            m_hoverStyle(m_style);
        if (m_activeStyle && m_state->pressed)
            m_activeStyle(m_style);
    }
    if (m_focusStyle && m_focus.isFocused(window))
        m_focusStyle(m_style);

    const bool pushText = !m_style.text.isEmpty();
    if (pushText)
        window.pushTextStyle(m_style.text);
    ArenaVector<NodeId> ids;
    ids.reserve(m_children.size());
    for (AnyElement &c : m_children)
        ids.push_back(c.requestLayout(window, app));
    if (pushText)
        window.popTextStyle();
    m_layout = window.requestLayout(m_style.layout, ids);
    return m_layout;
}

void Div::prepaint(Rect bounds, Window &window, App &app)
{
    if (m_style.layout.display == Display::None)
        return;
    if (m_state)
        (void)window.elementState<InteractState>(); // keep it alive
    if (needsHitbox())
        m_hitbox = window.insertHitbox(bounds, m_blockMouse ? HitboxBehavior::BlockMouse : HitboxBehavior::Normal,
                                       isPressable(), takesPresses());

    const Point scroll = isScrollable() ? prepaintScroll(bounds, window) : Point{};
    prepaintChildren(bounds, scroll, window, app);
}

// The children in the frame's state this element sets: its content mask, its text style, its
// scroll's offset and frame.
void Div::prepaintChildren(Rect bounds, Point scroll, Window &window, App &app)
{
    const bool clip = m_style.layout.overflowX != Overflow::Visible || m_style.layout.overflowY != Overflow::Visible;
    if (clip)
        window.pushContentMask(bounds.inset(m_style.layout.border));
    // The text style holds in every phase: a list renders its rows in prepaint.
    const bool pushText = !m_style.text.isEmpty();
    if (pushText)
        window.pushTextStyle(m_style.text);
    window.pushElementOffset(-scroll);
    if (m_scrollState)
        window.pushScrollFrame(*m_scrollState, bounds.inset(m_style.layout.border),
                               m_style.layout.overflowX == Overflow::Scroll,
                               m_style.layout.overflowY == Overflow::Scroll, m_hitbox);
    for (AnyElement &c : m_children)
        c.prepaint(window, app);
    if (m_scrollState)
        window.popScrollFrame();
    window.popElementOffset();
    if (pushText)
        window.popTextStyle();
    if (clip)
        window.popContentMask();
}

// The scroll view's state for this frame (its viewport, content, offset clamped): how far its
// content is moved.
Point Div::prepaintScroll(Rect bounds, Window &window)
{
    ScrollState &st = m_scrollHandle ? *m_scrollHandle : window.elementState<ScrollState>();
    m_scrollState = &st;
    m_thumbDrag = &window.elementState<ThumbDrag>();
    st.viewport = bounds.inset(m_style.layout.border).size;
    st.content = window.nodeLayout(m_layout).contentSize;
    st.scrollBy({});
    return {m_style.layout.overflowX == Overflow::Scroll ? st.offset.x : 0,
            m_style.layout.overflowY == Overflow::Scroll ? st.offset.y : 0};
}

void Div::paint(Rect bounds, Window &window, App &app)
{
    if (m_style.layout.display == Display::None)
        return;
    const bool fade = m_style.opacity < 1;
    if (fade)
        window.pushOpacity(m_style.opacity);
    paintBox(bounds, window);
    const bool node = hasDispatchNode();
    if (node)
        window.pushDispatchNode(m_focus.id(), m_keyContext);
    registerMouseListeners(window);
    registerDragAndDrop(window);
    registerPinch(window);
    registerKeyListeners(window);
    const AccessibilityScope access = beginAccessibility(bounds, window);
    paintChildren(bounds, window, app);
    endAccessibility(access, window);
    if (m_scrollState && !m_hideScrollbar)
        paintScrollbars(bounds, window);
    if (node)
        window.popDispatchNode();
    if (fade)
        window.popOpacity();
}

// Its shadows, background and border, and its cursor.
void Div::paintBox(Rect bounds, Window &window) const
{
    const Style &s = m_style;
    if (s.shadowCount)
        window.paintShadows(bounds, s.cornerRadii, std::span<const BoxShadow>(s.shadows.data(), s.shadowCount));
    window.paintQuad(bounds, s.background, s.layout.border, s.borderColor, s.cornerRadii);
    if (s.cursor && m_hitbox)
        window.setCursorStyle(m_hitbox, *s.cursor);
}

// Keys reach it on their way (a node of the dispatch tree): it tracks focus, has a key context,
// key listeners or actions.
bool Div::hasDispatchNode() const
{
    return bool(m_focus) || anyNonEmpty(m_keyContext, m_keyDown, m_keyUp, m_captureKeyDown, m_actions);
}

// The children inside its clip (overflow other than visible) with its text style.
void Div::paintChildren(Rect bounds, Window &window, App &app)
{
    const Style &s = m_style;
    const bool clip = s.layout.overflowX != Overflow::Visible || s.layout.overflowY != Overflow::Visible;
    if (clip)
        window.pushContentMask(bounds.inset(s.layout.border));
    const bool pushText = !s.text.isEmpty();
    if (pushText)
        window.pushTextStyle(s.text);
    for (AnyElement &c : m_children)
        c.paint(window, app);
    if (pushText)
        window.popTextStyle();
    if (clip)
        window.popContentMask();
}

namespace {

// A point's coordinate along an axis (0: x, 1: y), and a point with only that one.
float coord(Point p, int axis)
{
    return axis == 0 ? p.x : p.y;
}

Point pointAlong(int axis, float v)
{
    return axis == 0 ? Point{v, 0} : Point{0, v};
}

// One axis of a scroll view: the view's and the content's length, the box's, the offset and its
// largest value.
struct Along {
    float view, content, box, offset, max;
};

Along along(int axis, Rect inner, const ScrollState &st)
{
    if (axis == 0)
        return {st.viewport.width, st.content.width, inner.width(), st.offset.x, st.maxOffset().x};
    return {st.viewport.height, st.content.height, inner.height(), st.offset.y, st.maxOffset().y};
}

} // namespace

// A thumb along one axis of a scroll view's padding box `inner`: 6 px thick, 2 px in from the
// edges, as long as the view's share of the content (24 px at least, the track at most), placed by
// the offset; none when the content fits.
std::optional<Div::Thumb> Div::thumbOn(int axis, Rect inner, const ScrollState &st)
{
    constexpr float thickness = 6;
    constexpr float inset = 2;
    const Along a = along(axis, inner, st);
    if (a.content <= a.view + 0.5f)
        return std::nullopt;
    const float track = a.box - 2 * inset;
    const float length = std::min(track, std::max(24.0f, track * a.view / a.content));
    const float free = track - length;
    const float at = inset + free * a.offset / a.max; // max > 0.5: the content does not fit
    const float perPx = free > 0 ? a.max / free : 0;
    if (axis == 0)
        return Thumb{Rect::fromXYWH(inner.left() + at, inner.bottom() - thickness - inset, length, thickness), perPx};
    return Thumb{Rect::fromXYWH(inner.right() - thickness - inset, inner.top() + at, thickness, length), perPx};
}

void Div::paintScrollbars(Rect bounds, Window &window)
{
    const Rect inner = bounds.inset(m_style.layout.border);
    const bool scrolls[] = {m_style.layout.overflowX == Overflow::Scroll, m_style.layout.overflowY == Overflow::Scroll};
    for (int axis : {0, 1}) {
        std::optional<Thumb> &thumb = m_thumbDrag->thumbs[axis];
        thumb = scrolls[axis] ? thumbOn(axis, inner, *m_scrollState) : std::nullopt;
        if (thumb) // (round ends)
            window.paintQuad(thumb->rect, Background::solid(rgba(0x8080808c)), {}, transparent(),
                             Corners::all(std::min(thumb->rect.width(), thumb->rect.height()) / 2));
    }
    registerThumbDrag(window);
}

bool Div::ThumbDrag::press(Point p, const ScrollState &st)
{
    for (int a : {0, 1}) {
        if (thumbs[a] && thumbs[a]->rect.contains(p)) {
            axis = a;
            startPointer = coord(p, a);
            startOffset = coord(st.offset, a);
            offsetPerPx = thumbs[a]->offsetPerPx;
            return true;
        }
    }
    return false;
}

namespace {

// A mouse press on a draggable element, kept across frames: down where, and whether its drag began.
struct DragPress {
    bool down = false;
    bool started = false;
    Point at;
    void press(const MouseDownEvent &e, bool onTheElement)
    {
        if (e.button == MouseButton::Left && e.pointer == PointerKind::Mouse && onTheElement)
            *this = DragPress{true, false, e.position};
    }
    // The press moved past `slop` with its button held: the drag begins (once a press).
    bool movedPast(const MouseMoveEvent &e, float slop)
    {
        if (!down || started || e.pressedButton != MouseButton::Left)
            return false;
        const Point d = e.position - at;
        started = std::max(std::abs(d.x), std::abs(d.y)) > slop;
        return started;
    }
};

} // namespace

// Drag and drop: a drop target's listeners (Window::onDrag) and a draggable element's press,
// moved past the platform's slop, starting the platform's drag of its data.
void Div::registerDragAndDrop(Window &window)
{
    if (m_dragOver)
        window.onDrag(m_hitbox, m_dragOver, m_drop);
    if (!m_draggable)
        return;
    DragPress *press = &window.elementState<DragPress>();
    const Draggable *drag = m_draggable;
    const HitboxId hitbox = m_hitbox;
    window.onMouseEvent([press, drag, hitbox](const PlatformInput &input, DispatchPhase phase, Window &w, App &app) {
        if (phase != DispatchPhase::Bubble)
            return;
        if (const auto *down = std::get_if<MouseDownEvent>(&input))
            press->press(*down, w.isHovered(hitbox));
        else if (std::holds_alternative<MouseUpEvent>(input))
            press->down = false;
        else if (const auto *move = std::get_if<MouseMoveEvent>(&input);
                 move && press->movedPast(*move, app.platform().touchSlop()))
            startPlatformDrag(*drag, w);
    });
}

void Div::startPlatformDrag(const Draggable &drag, Window &window)
{
    PlatformWindow *p = window.platformWindow();
    if (p && p->startDrag(drag.data, drag.allowed))
        window.onDragEnded(drag.ended);
}

bool Div::ThumbDrag::move(Point p, ScrollState &st) const
{
    const float target = startOffset + (coord(p, axis) - startPointer) * offsetPerPx;
    return st.scrollBy(pointAlong(axis, target - coord(st.offset, axis)));
}

// A press on a thumb and the mouse's moves scroll by as much as the thumb moves along its track,
// the content getting none of them; the release ends it.
void Div::registerThumbDrag(Window &window)
{
    ThumbDrag *drag = m_thumbDrag;
    ScrollState *st = m_scrollState;
    window.onMouseEvent([drag, st](const PlatformInput &input, DispatchPhase phase, Window &w, App &) {
        if (phase != DispatchPhase::Capture)
            return;
        const ThumbDrag::Outcome outcome = drag->handle(input, *st);
        if (outcome == ThumbDrag::Outcome::Scrolled)
            w.refresh();
        if (outcome != ThumbDrag::Outcome::NotTaken)
            w.stopPropagation();
    });
}

Div::ThumbDrag::Outcome Div::ThumbDrag::handle(const PlatformInput &input, ScrollState &st)
{
    if (const auto *down = std::get_if<MouseDownEvent>(&input)) {
        const bool mouse = down->button == MouseButton::Left && down->pointer == PointerKind::Mouse;
        return mouse && press(down->position, st) ? Outcome::Taken : Outcome::NotTaken;
    }
    if (axis < 0)
        return Outcome::NotTaken;
    if (const auto *m = std::get_if<MouseMoveEvent>(&input))
        return move(m->position, st) ? Outcome::Scrolled : Outcome::Taken;
    if (std::holds_alternative<MouseUpEvent>(input)) {
        axis = -1;
        return Outcome::Taken;
    }
    return Outcome::NotTaken;
}

void Div::registerMouseListeners(Window &window)
{
    if (!m_hitbox)
        return;
    const HitboxId hitbox = m_hitbox;
    // `this` lives in the frame's arena exactly as long as the listeners registered here.
    Div *self = this;

    if (m_state && (m_hoverStyle || !m_hoverListeners.empty())) {
        window.onMouseEvent([self, hitbox](const PlatformInput &input, DispatchPhase phase, Window &w, App &app) {
            if (phase != DispatchPhase::Capture || std::holds_alternative<KeyDownEvent>(input))
                return;
            const bool now = w.isHovered(hitbox);
            if (now == self->m_state->hovered)
                return;
            self->m_state->hovered = now;
            if (self->m_hoverStyle)
                w.refresh();
            for (const HoverListener &l : self->m_hoverListeners)
                l(now, w, app);
        });
    }

    for (const LongPressListener &l : m_longPress)
        window.onLongPress(hitbox, l);
    if (m_claimTouchDrag)
        window.claimTouchDrag(hitbox);

    if (!m_mouseDown.empty() || m_focus || m_state) {
        window.onMouseEvent([self, hitbox](const PlatformInput &input, DispatchPhase phase, Window &w, App &app) {
            const auto *down = std::get_if<MouseDownEvent>(&input);
            if (!down || phase != DispatchPhase::Bubble || !w.isHovered(hitbox))
                return;
            if (self->m_focus && !w.defaultPrevented()) {
                w.focus(self->m_focus);
                w.preventDefault();
            }
            if (self->m_state && down->button == MouseButton::Left) {
                self->m_state->pressed = true;
                self->m_state->down = *down;
                if (self->m_activeStyle)
                    w.refresh();
            }
            for (const MouseDownEntry &e : self->m_mouseDown) {
                if (e.button == down->button)
                    e.f(*down, w, app);
            }
        });
    }

    if (!m_mouseUp.empty() || m_state) {
        window.onMouseEvent([self, hitbox](const PlatformInput &input, DispatchPhase phase, Window &w, App &app) {
            const auto *up = std::get_if<MouseUpEvent>(&input);
            if (!up)
                return;
            InteractState *st = self->m_state;
            if (phase == DispatchPhase::Capture) {
                // Released elsewhere: no click, and the pressed look goes.
                if (st && st->pressed && !w.isHovered(hitbox)) {
                    st->pressed = false;
                    if (self->m_activeStyle)
                        w.refresh();
                }
                return;
            }
            if (!w.isHovered(hitbox))
                return;
            for (const MouseUpEntry &e : self->m_mouseUp) {
                if (e.button == up->button)
                    e.f(*up, w, app);
            }
            if (st && st->pressed && up->button == MouseButton::Left) {
                st->pressed = false;
                if (self->m_activeStyle)
                    w.refresh();
                if (!self->m_click.empty() && !self->isDisabled()) {
                    ClickEvent click;
                    click.down = st->down;
                    click.up = *up;
                    for (const ClickListener &l : self->m_click)
                        l(click, w, app);
                    w.stopPropagation(); // the innermost clickable element takes the click
                }
            }
        });
    }

    if (!m_mouseMove.empty()) {
        window.onMouseEvent([self, hitbox](const PlatformInput &input, DispatchPhase phase, Window &w, App &app) {
            const auto *move = std::get_if<MouseMoveEvent>(&input);
            if (!move || phase != DispatchPhase::Bubble)
                return;
            // A drag that started here follows the pointer outside too.
            if (w.isHovered(hitbox) || (self->m_state && self->m_state->pressed))
                for (const MouseMoveListener &l : self->m_mouseMove)
                    l(*move, w, app);
        });
    }

    if (m_scrollState || !m_scroll.empty()) {
        window.onMouseEvent([self, hitbox](const PlatformInput &input, DispatchPhase phase, Window &w, App &app) {
            const auto *wheel = std::get_if<ScrollWheelEvent>(&input);
            if (!wheel || phase != DispatchPhase::Bubble || !w.isHovered(hitbox))
                return;
            for (const ScrollListener &l : self->m_scroll)
                l(*wheel, w, app);
            if (!w.propagating() || !self->m_scrollState)
                return;
            Point delta = wheel->delta;
            const LayoutStyle &ls = self->m_style.layout;
            const bool canX = ls.overflowX == Overflow::Scroll;
            const bool canY = ls.overflowY == Overflow::Scroll;
            if (wheel->modifiers.shift && canX && delta.x == 0)
                std::swap(delta.x, delta.y);
            if (!canX)
                delta.x = 0;
            if (!canY)
                delta.y = 0;
            // An inner list at its end lets the wheel scroll the page around it.
            if (self->m_scrollState->scrollBy(delta)) {
                w.refresh();
                w.stopPropagation();
            }
        });
    }
}

// A pinch around a point over it: its listeners, innermost first (as a wheel's).
void Div::registerPinch(Window &window)
{
    if (m_pinch.empty() || !m_hitbox)
        return;
    const HitboxId hitbox = m_hitbox;
    const Div *self = this;
    window.onMouseEvent([self, hitbox](const PlatformInput &input, DispatchPhase phase, Window &w, App &app) {
        const auto *pinch = std::get_if<PinchEvent>(&input);
        if (!pinch || phase != DispatchPhase::Bubble || !w.isHovered(hitbox))
            return;
        for (const PinchListener &l : self->m_pinch)
            l(*pinch, w, app);
    });
}

void Div::registerKeyListeners(Window &window)
{
    Div *self = this;
    if (!m_captureKeyDown.empty()) {
        window.onKeyEvent([self](const PlatformInput &input, DispatchPhase phase, Window &w, App &app) {
            const auto *down = std::get_if<KeyDownEvent>(&input);
            if (!down || phase != DispatchPhase::Capture)
                return;
            for (const KeyDownListener &l : self->m_captureKeyDown) {
                l(*down, w, app);
                if (!w.propagating())
                    return;
            }
        });
    }
    if (!m_keyDown.empty() || !m_keyUp.empty() || (m_focus && !m_click.empty())) {
        window.onKeyEvent([self](const PlatformInput &input, DispatchPhase phase, Window &w, App &app) {
            if (phase != DispatchPhase::Bubble)
                return;
            if (const auto *down = std::get_if<KeyDownEvent>(&input)) {
                for (const KeyDownListener &l : self->m_keyDown) {
                    l(*down, w, app);
                    if (!w.propagating())
                        return;
                }
                // A focused clickable element is pressed with Enter or Space.
                const Keystroke &k = down->keystroke;
                if (self->m_focus && self->m_focus.isFocused(w) && !self->m_click.empty() && !self->isDisabled()
                    && !k.modifiers.any() && (k.key == u"enter" || k.key == u"space")) {
                    ClickEvent click;
                    click.isKeyboard = true;
                    for (const ClickListener &l : self->m_click)
                        l(click, w, app);
                    w.stopPropagation();
                }
            } else if (const auto *up = std::get_if<KeyUpEvent>(&input)) {
                for (const KeyUpListener &l : self->m_keyUp)
                    l(*up, w, app);
            }
        });
    }
    for (const ActionEntry &a : m_actions)
        window.onAction(a.action, a.f);
}

NodeId Canvas::requestLayout(Window &window, App &)
{
    return window.requestLayout(m_style.layout, {});
}

void Canvas::prepaint(Rect bounds, Window &window, App &app)
{
    if (m_prepaint)
        m_prepaint(bounds, window, app);
}

void Canvas::paint(Rect bounds, Window &window, App &app)
{
    const bool fade = m_style.opacity < 1;
    if (fade)
        window.pushOpacity(m_style.opacity);
    window.paintQuad(bounds, m_style.background, m_style.layout.border, m_style.borderColor, m_style.cornerRadii);
    if (m_painter)
        m_painter(bounds, window, app);
    if (fade)
        window.popOpacity();
}

} // namespace brulion::atrament
