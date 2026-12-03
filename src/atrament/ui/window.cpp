#include "ui/window.h"

#include "text/textsystem.h"
#include "ui/frametiming.h"
#include "ui/div.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <limits>

namespace brulion::atrament {

void Window::Frame::clear()
{
    // The order matters: listeners and handlers live in the arena.
    scene.clear();
    hitboxes.clear();
    hitTest.clear();
    cursors.clear();
    mouseListeners.clear();
    dispatchNodes.clear();
    keyListeners.clear();
    longPressListeners.clear();
    touchDragClaims.clear();
    actionListeners.clear();
    scrollTargets.clear();
    inputFocus = 0;
    inputHandler = nullptr;
    views.clear();
    accessibility.clear();
    arena.reset();
}

Window::Window(App &app, PlatformWindow &platform, AnyView root)
    : m_app(app)
    , m_platform(&platform)
    , m_root(root)
{
    PlatformWindow::Callbacks callbacks;
    callbacks.frame = [this] { draw(); };
    callbacks.input = [this](const PlatformInput &input) { return dispatchInput(input); };
    callbacks.resized = [this] {
        m_safeArea = m_platform->safeArea();
        refresh();
    };
    callbacks.activeChanged = [this](bool active) {
        refresh();
        if (m_activeChanged)
            m_activeChanged(active);
    };
    callbacks.inputHandler = [this] { return inputHandler(); };
    callbacks.dragEntered = [this](Point p, const DragOffer &offer) {
        m_dragOffer = offer;
        return dragOver(p);
    };
    callbacks.dragMoved = [this](Point p) { return dragOver(p); };
    callbacks.dragLeft = [this] { m_dragOffer.reset(); };
    callbacks.dropped = [this](Point p, const DragData &data, DropAction action) { return drop(p, data, action); };
    callbacks.dragEnded = [this](DropAction action) {
        if (DragEndedListener ended = std::exchange(m_dragEnded, {}))
            m_app.update([&] { ended(action, *this, m_app); });
    };
    // (Taken at once: a fling's next step, before the frame's layout, ends it with animations off.)
    callbacks.appearanceChanged = [this] {
        m_appearance = m_platform->appearance();
        refresh();
    };
    m_platform->setCallbacks(std::move(callbacks));
    // The window keeps its root view alive (as GPUI's windows do): the handle that opened it may go.
    m_app.retain(m_root.id);
    m_viewport = m_platform->contentSize();
    m_scale = m_platform->scaleFactor();
    m_safeArea = m_platform->safeArea();
    m_appearance = m_platform->appearance();
    refresh();
}

void Window::detachPlatform()
{
    if (m_platform)
        m_platform->setCallbacks({});
    m_platform = nullptr;
}

Window::~Window()
{
    detachPlatform();
    m_app.release(m_root.id);
    // Element states and frames go before the arena's objects they might point into.
    m_states.clear();
    m_frames[0].clear();
    m_frames[1].clear();
}

void Window::refresh()
{
    if (!m_platform || (m_refreshRequested && !m_drawing))
        return;
    m_refreshRequested = true;
    m_platform->requestFrame();
}

const Scene &Window::scene() const
{
    return rendered().scene;
}

void Window::recordView(EntityId id)
{
    if (m_building)
        m_building->views.push_back(id);
}

bool Window::drewEntity(EntityId id) const
{
    const auto &views = rendered().views;
    return std::binary_search(views.begin(), views.end(), id);
}

namespace {
// The profiler's record of a frame (ui/frametiming.h; it keeps it while tracing is on).
void recordFrame(FrameTiming &timing, std::uint64_t frame, FrameTiming::Clock::time_point built,
                 FrameTiming::Clock::time_point presented, std::size_t primitives)
{
    timing.frame = frame;
    if (timing.laidOut == FrameTiming::Clock::time_point {}) // (an empty root)
        timing.laidOut = timing.prepainted = built;
    timing.painted = built;
    timing.presentStart = built;
    timing.presentEnd = presented;
    timing.primitives = primitives;
    recordFrameTiming(timing);
}
} // namespace

void Window::draw()
{
    if (m_drawing || !m_platform)
        return;
    m_refreshRequested = false;
    const auto started = std::chrono::steady_clock::now();
    FrameTiming timing; // (the profiler's record: ui/frametiming.h)
    timing.window = this;
    timing.start = started;
    m_app.update([&] {
        // A fling moves its container to where it is at this frame's time.
        if (m_fling.active)
            stepFling();
        m_drawing = true;
        const int buildIndex = 1 - m_renderedIndex;
        Frame &frame = m_frames[buildIndex];
        frame.clear();
        m_building = &frame;
        ++m_frameCount;
        m_viewport = m_platform->contentSize();
        m_scale = std::max(0.25f, m_platform->scaleFactor());
        m_modifiers = m_platform->modifiers();
        m_layout.clear();
        m_idStack.assign(1, kHashSeed);
        m_offsets.assign(1, Point {});
        m_masks.assign(1, Rect { {}, m_viewport });
        m_opacity.assign(1, 1.0f);
        m_textStyles.assign(1, TextStyle {});
        m_dispatchStack.clear();
        m_scrollFrames.clear();
        m_reveal.reset();
        frame.dispatchNodes.push_back(DispatchNode {});
        m_dispatchStack.push_back(0);
        m_app.atlas().beginFrame();
        m_accessStack.clear();
        m_accessHidden = 0;
        {
            ArenaScope scope(frame.arena);
            AnyElement root = ViewElement(m_root);
            if (!root.isEmpty()) {
                root.layoutAsRoot(m_viewport, *this, m_app);
                timing.laidOut = std::chrono::steady_clock::now();
                root.prepaintAt({}, *this, m_app);
                computeHitTest(frame, m_mouse);
                timing.prepainted = std::chrono::steady_clock::now();
                if (m_accessibilityEnabled)
                    beginAccessibilityNode(Role::Window, Rect{{}, m_viewport}, 0x77696e646f77ull);
                root.paint(*this, m_app);
                m_accessStack.clear();
                frame.accessibility.finish();
            }
        }
        std::sort(frame.views.begin(), frame.views.end());
        m_renderedIndex = buildIndex;
        m_drawnFocus = m_focused;
        m_building = nullptr;
        m_drawing = false;
        if (revealPending())
            refresh(); // the next frame shows it
        if (m_fling.active)
            m_platform->requestAnimationFrame();

        dropStaleStates();
        m_app.textSystem().endFrame();
        if (m_frameCount % 64 == 0)
            m_app.atlas().collectGarbage(256);
        presentFrame(frame, m_frames[1 - buildIndex], timing, started);
    });
}

// Element state nobody asked for in this frame is gone with its element.
void Window::dropStaleStates()
{
    std::erase_if(m_states, [frame = m_frameCount](const auto &state) { return state.second->lastFrame != frame; });
}

// The frame built shown: its numbers, the cursor, its damage on `previous` (for a platform that
// draws only that), the platform's present, the profiler's record, the accessibility tree's
// changes since `previous`.
void Window::presentFrame(Frame &frame, const Frame &previous, FrameTiming &timing,
                          std::chrono::steady_clock::time_point started)
{
    m_stats.primitives = frame.scene.size();
    m_stats.layoutNodes = m_layout.nodeCount();
    m_stats.hitboxes = frame.hitboxes.size();
    m_stats.arenaBytes = frame.arena.used();
    const auto built = std::chrono::steady_clock::now();
    m_stats.buildMicros = std::chrono::duration<double, std::micro>(built - started).count();
    updateCursor();
    if (m_platform->usesDamage())
        frame.scene.setDamage(damageSince(previous.scene, frame.scene));
    m_platform->present(frame.scene, m_app.atlas());
    const auto presented = std::chrono::steady_clock::now();
    m_stats.presentMicros = std::chrono::duration<double, std::micro>(presented - built).count();
    recordFrame(timing, m_frameCount, built, presented, frame.scene.size());
    m_platform->inputStateChanged();
    if (m_accessibilityEnabled) {
        // The previous frame's tree is intact until the next frame starts.
        diffAccessibilityTrees(previous.accessibility, frame.accessibility, m_accessEvents);
        if (!m_accessEvents.empty()) {
            // A bridge answering questions in the call must not start a frame inside this one.
            m_drawing = true;
            m_platform->accessibilityChanged(m_accessEvents);
            m_drawing = false;
        }
    }
}

// The pixels `scene` changes on `previous`, the frame presented before it; none (all of them) for
// the first frame and after the size or the scale changed.
std::optional<Rect> Window::damageSince(const Scene &previous, const Scene &scene)
{
    const bool same = m_damageScale == m_scale && m_damageViewport == m_viewport;
    m_damageScale = m_scale;
    m_damageViewport = m_viewport;
    if (!same)
        return std::nullopt;
    return sceneDamage(previous, scene);
}

// --- accessibility

void Window::setAccessibilityEnabled(bool on)
{
    if (m_accessibilityEnabled == on)
        return;
    m_accessibilityEnabled = on;
    refresh();
}

AccessibilityNode *Window::beginAccessibilityNode(Role role, Rect bounds, std::uint64_t key)
{
    if (!m_accessibilityEnabled || m_accessHidden > 0 || !m_building)
        return nullptr;
    Arena *arena = Arena::current();
    if (!arena)
        return nullptr;
    AccessibilityNode *parent = m_accessStack.empty() ? nullptr : m_accessStack.back();
    if (parent)
        parent->adoptable = false; // the row's root made a node of its own
    auto *node = arena->make<AccessibilityNode>();
    node->id = (key ? hashCombine(currentElementId(), key) : currentElementId()) | 1;
    node->role = role;
    node->bounds = bounds;
    node->states.offscreen = !bounds.intersects(contentMask()) && role != Role::Window;
    node->nameFromContent = takesNameFromContent(role);
    m_building->accessibility.add(node, parent ? parent->treeIndex : -1);
    m_accessStack.push_back(node);
    return node;
}

void Window::endAccessibilityNode()
{
    if (!m_accessStack.empty())
        m_accessStack.pop_back();
}

AccessibilityNode *Window::currentAccessibilityNode()
{
    if (!m_accessibilityEnabled || m_accessHidden > 0 || m_accessStack.empty())
        return nullptr;
    return m_accessStack.back();
}

AccessibilityNode *Window::adoptAccessibilityNode()
{
    AccessibilityNode *node = currentAccessibilityNode();
    if (!node || !node->adoptable)
        return nullptr;
    node->adoptable = false;
    return node;
}

void Window::addAccessibilityText(std::u16string_view text, Rect bounds, const TextLayout *layout,
                                  std::span<const TextPaintStyle> styles)
{
    AccessibilityNode *node = currentAccessibilityNode();
    if (!node || text.empty())
        return;
    node->adoptable = false;
    if (takesNameFromContent(node->role)) {
        // The text names its node (unless the node has a label of its own); it is not a node.
        if (!node->nameFromContent)
            return;
        if (node->name.empty()) {
            node->name = text;
        } else {
            Arena *arena = Arena::current();
            const std::size_t n = node->name.size() + 1 + text.size();
            auto *p = static_cast<char16_t *>(arena->allocate(n * sizeof(char16_t), alignof(char16_t)));
            std::copy(node->name.begin(), node->name.end(), p);
            p[node->name.size()] = u' ';
            std::copy(text.begin(), text.end(), p + node->name.size() + 1);
            node->name = {p, n};
        }
        return;
    }
    if (AccessibilityNode *t = beginAccessibilityNode(Role::Text, bounds)) {
        t->name = text;
        t->textLayout = layout;
        t->textStyles = layout ? styles : std::span<const TextPaintStyle>();
        t->textOrigin = bounds.origin;
        endAccessibilityNode();
    }
}

void Window::pushAccessibilityHidden()
{
    if (m_accessibilityEnabled)
        ++m_accessHidden;
}

void Window::popAccessibilityHidden()
{
    if (m_accessHidden > 0)
        --m_accessHidden;
}

void Window::pushAccessibilityBox(Rect box)
{
    const std::size_t nodes = m_building ? m_building->accessibility.size() : 0;
    m_accessBoxes.push_back(AccessibilityBox{box, m_accessStack.size(), nodes});
}

void Window::popAccessibilityBox()
{
    if (!m_accessBoxes.empty())
        m_accessBoxes.pop_back();
}

std::optional<Rect> Window::accessibilityBoxAround() const
{
    if (m_accessBoxes.empty() || m_accessStack.empty())
        return std::nullopt;
    // Pushed while the node's parent was the innermost node, and the node the first one after it.
    const AccessibilityBox &box = m_accessBoxes.back();
    if (box.depth + 1 != m_accessStack.size() || box.nodes != std::size_t(m_accessStack.back()->treeIndex))
        return std::nullopt;
    return box.bounds;
}

std::u16string_view Window::accessibilityString(std::u16string_view s)
{
    Arena *arena = Arena::current();
    if (!arena || s.empty())
        return {};
    auto *p = static_cast<char16_t *>(arena->allocate(s.size() * sizeof(char16_t), alignof(char16_t)));
    std::copy(s.begin(), s.end(), p);
    return {p, s.size()};
}

bool Window::performAccessibilityAction(AccessNodeId id, const AccessibilityActionRequest &request)
{
    if (!m_platform || m_drawing)
        return false;
    m_defaultPrevented = false;
    m_propagate = true;
    return m_app.update([&] {
        const AccessibilityTree &tree = rendered().accessibility;
        const AccessibilityNode *node = tree.find(id);
        if (!node)
            return false;
        if ((node->actions & actionBit(request.action)) && node->handler && node->handler(request, *this, m_app))
            return true;
        switch (request.action) {
        case AccessibilityAction::ScrollIntoView: return scrollIntoView(tree, *node);
        case AccessibilityAction::ScrollForward:
        case AccessibilityAction::ScrollBackward:
            return scrollPage(*node, request.action == AccessibilityAction::ScrollForward);
        case AccessibilityAction::ScrollTo: {
            if (!node->scrollState)
                return false;
            ScrollState &st = *node->scrollState;
            const Point target{node->scrollX ? request.offset.x : st.offset.x,
                               node->scrollY ? request.offset.y : st.offset.y};
            if (!st.scrollBy(target - st.offset))
                return false;
            refresh();
            return true;
        }
        default: return false;
        }
    });
}

bool Window::scrollIntoView(const AccessibilityTree &tree, const AccessibilityNode &node)
{
    // From the innermost scrolling node out: each scrolls the least that shows what is left of the
    // target (a target taller than the viewport shows its start).
    Rect target = node.bounds;
    bool moved = false;
    for (const AccessibilityNode *s = tree.node(node.scrollAncestor); s; s = tree.node(s->scrollAncestor)) {
        if (!s->scrollState)
            continue;
        const Rect vp = s->scrollViewport;
        Point delta;
        if (s->scrollY) {
            if (target.top() < vp.top() || target.height() > vp.height())
                delta.y = target.top() - vp.top();
            else if (target.bottom() > vp.bottom())
                delta.y = target.bottom() - vp.bottom();
        }
        if (s->scrollX) {
            if (target.left() < vp.left() || target.width() > vp.width())
                delta.x = target.left() - vp.left();
            else if (target.right() > vp.right())
                delta.x = target.right() - vp.right();
        }
        ScrollState &st = *s->scrollState;
        const Point before = st.offset;
        st.scrollBy(delta);
        const Point applied = st.offset - before;
        if (!(applied == Point{}))
            moved = true;
        target = target.translated(-applied);
    }
    if (moved)
        refresh();
    return moved;
}

void Window::pushScrollFrame(ScrollState &state, Rect viewport, bool x, bool y, HitboxId hitbox)
{
    m_scrollFrames.push_back(ScrollFrame{&state, viewport, x, y});
    if (m_building && hitbox)
        m_building->scrollTargets.push_back(ScrollTarget{&state, hitbox, x, y});
}

void Window::popScrollFrame()
{
    if (!m_scrollFrames.empty())
        m_scrollFrames.pop_back();
}

void Window::revealRect(Rect rect)
{
    m_reveal = rect;
    m_revealFrames = m_scrollFrames;
}

bool Window::revealPending()
{
    if (!m_reveal)
        return false;
    // As scrollIntoView: from the innermost container out, each the least that shows the rest.
    Rect target = *m_reveal;
    m_reveal.reset();
    bool moved = false;
    for (auto it = m_revealFrames.rbegin(); it != m_revealFrames.rend(); ++it) {
        const Rect vp = it->viewport;
        Point delta;
        if (it->y) {
            if (target.top() < vp.top() || target.height() > vp.height())
                delta.y = target.top() - vp.top();
            else if (target.bottom() > vp.bottom())
                delta.y = target.bottom() - vp.bottom();
        }
        if (it->x) {
            if (target.left() < vp.left() || target.width() > vp.width())
                delta.x = target.left() - vp.left();
            else if (target.right() > vp.right())
                delta.x = target.right() - vp.right();
        }
        const Point before = it->state->offset;
        it->state->scrollBy(delta);
        const Point applied = it->state->offset - before;
        if (!(applied == Point{}))
            moved = true;
        target = target.translated(-applied);
    }
    m_revealFrames.clear();
    return moved;
}

bool Window::scrollPage(const AccessibilityNode &node, bool forward)
{
    if (!node.scrollState)
        return false;
    // A page less a little, so the line at the edge stays in view as the screen reader's anchor.
    const float sign = forward ? 1.0f : -1.0f;
    Point delta;
    if (node.scrollY)
        delta.y = sign * std::max(1.0f, node.scrollViewport.height() * 0.875f);
    else if (node.scrollX)
        delta.x = sign * std::max(1.0f, node.scrollViewport.width() * 0.875f);
    if (!node.scrollState->scrollBy(delta))
        return false;
    refresh();
    return true;
}

// --- layout

NodeId Window::requestLayout(const LayoutStyle &style, std::span<const NodeId> children)
{
    return m_layout.newNode(style, children);
}

NodeId Window::requestMeasuredLayout(const LayoutStyle &style, MeasureFunction measure)
{
    return m_layout.newLeaf(style, std::move(measure));
}

NodeId Window::requestMeasuredLayout(const LayoutStyle &style, MeasureFunction measure, std::uint64_t measureKey)
{
    return m_layout.newLeaf(style, std::move(measure), measureKey);
}

Rect Window::layoutBounds(NodeId node) const
{
    return m_layout.absolute(node).translated(elementOffset());
}

// --- stacks

void Window::pushElementId(ElementId id)
{
    m_idStack.push_back(hashCombine(m_idStack.back(), id.value));
}

void Window::popElementId()
{
    if (m_idStack.size() > 1)
        m_idStack.pop_back();
}

void Window::pushElementOffset(Point offset)
{
    m_offsets.push_back(m_offsets.back() + offset);
}

void Window::popElementOffset()
{
    if (m_offsets.size() > 1)
        m_offsets.pop_back();
}

void Window::pushContentMask(Rect mask)
{
    m_masks.push_back(m_masks.back().intersected(mask));
}

void Window::popContentMask()
{
    if (m_masks.size() > 1)
        m_masks.pop_back();
}

void Window::pushOpacity(float opacity)
{
    m_opacity.push_back(m_opacity.back() * std::clamp(opacity, 0.0f, 1.0f));
}

void Window::popOpacity()
{
    if (m_opacity.size() > 1)
        m_opacity.pop_back();
}

void Window::pushTextStyle(const TextStyleRefinement &refinement)
{
    TextStyle style = m_textStyles.back();
    refinement.applyTo(style);
    m_textStyles.push_back(std::move(style));
}

void Window::popTextStyle()
{
    if (m_textStyles.size() > 1)
        m_textStyles.pop_back();
}

ContentMask Window::deviceMask() const
{
    return ContentMask { contentMask().scaled(m_scale).roundedOut() };
}

// --- hit testing

HitboxId Window::insertHitbox(Rect bounds, HitboxBehavior behavior, bool pressable, bool takesPress)
{
    if (!m_building)
        return 0;
    m_building->hitboxes.push_back(
            Hitbox{bounds.intersected(contentMask()), behavior, pressable, contentMask(), takesPress});
    return HitboxId(m_building->hitboxes.size());
}

Rect Window::grownHitBounds(Rect bounds) const
{
    const float minimum = m_app.platform().minimumHitSize();
    const float w = std::max(bounds.width(), minimum);
    const float h = std::max(bounds.height(), minimum);
    return Rect{{bounds.center().x - w / 2, bounds.center().y - h / 2}, {w, h}};
}

namespace {
// How far `p` is from `r` (0 inside it).
float distanceTo(Rect r, Point p)
{
    const float dx = std::max({r.left() - p.x, 0.0f, p.x - r.right()});
    const float dy = std::max({r.top() - p.y, 0.0f, p.y - r.bottom()});
    return std::hypot(dx, dy);
}
} // namespace

HitboxId Window::nearestGrownHit(const Frame &frame, Point position, std::size_t floor) const
{
    HitboxId best = 0;
    float bestDistance = std::numeric_limits<float>::infinity();
    for (std::size_t i = frame.hitboxes.size(); i-- > floor;) {
        const Hitbox &h = frame.hitboxes[i];
        if (!h.pressable || !grownHitBounds(h.bounds).intersected(h.mask).contains(position))
            continue;
        // (Two grown boxes overlapping: the nearer drawn box takes it — each grows halfway.)
        const float distance = distanceTo(h.bounds, position);
        if (distance < bestDistance) {
            bestDistance = distance;
            best = HitboxId(i + 1);
        }
    }
    return best;
}

void Window::computeHitTest(Frame &frame, Point position)
{
    frame.hitTest = hitsAt(frame, position);
}

std::vector<HitboxId> Window::hitsAt(const Frame &frame, Point position) const
{
    std::vector<HitboxId> hits;
    std::size_t floor = 0; // (below what blocks the mouse nothing is hit, grown or not)
    for (std::size_t i = frame.hitboxes.size(); i-- > 0;) {
        const Hitbox &h = frame.hitboxes[i];
        if (h.bounds.contains(position)) {
            hits.push_back(HitboxId(i + 1));
            if (h.behavior == HitboxBehavior::BlockMouse) {
                floor = i + 1;
                break;
            }
        }
    }
    // The nearest pressable box, grown to the platform's minimum, on top — unless it is drawn here
    // itself (hit already: nothing nearer than a box that holds the point).
    const HitboxId grown = nearestGrownHit(frame, position, floor);
    if (grown == 0)
        return hits;
    if (std::find(hits.begin(), hits.end(), grown) == hits.end())
        hits.insert(hits.begin(), grown);
    return hits;
}

bool Window::isHovered(HitboxId hitbox) const
{
    if (hitbox == 0)
        return false;
    const Frame &f = m_building ? *m_building : rendered();
    return std::find(f.hitTest.begin(), f.hitTest.end(), hitbox) != f.hitTest.end();
}

Rect Window::hitboxBounds(HitboxId hitbox) const
{
    const Frame &f = m_building ? *m_building : rendered();
    if (hitbox == 0 || hitbox > f.hitboxes.size())
        return {};
    return f.hitboxes[hitbox - 1].bounds;
}

void Window::setCursorStyle(HitboxId hitbox, CursorStyle cursor)
{
    if (m_building && hitbox)
        m_building->cursors.push_back(CursorRequest { hitbox, cursor });
}

void Window::updateCursor()
{
    const Frame &f = rendered();
    CursorStyle cursor = CursorStyle::Arrow;
    bool found = false;
    for (HitboxId h : f.hitTest) {
        for (auto it = f.cursors.rbegin(); it != f.cursors.rend(); ++it) {
            if (it->hitbox == h) {
                cursor = it->cursor;
                found = true;
                break;
            }
        }
        if (found)
            break;
    }
    if (cursor != m_cursor && m_platform) {
        m_cursor = cursor;
        m_platform->setCursor(cursor);
    }
}

void Window::onMouseEvent(MouseListener listener)
{
    if (m_building)
        m_building->mouseListeners.push_back(listener);
}

// --- key dispatch

void Window::pushDispatchNode(std::uint64_t focusId, std::u16string_view keyContext)
{
    if (!m_building)
        return;
    DispatchNode node;
    node.parent = m_dispatchStack.empty() ? -1 : m_dispatchStack.back();
    node.focusId = focusId;
    node.keyContext = std::u16string(keyContext);
    m_building->dispatchNodes.push_back(std::move(node));
    m_dispatchStack.push_back(int(m_building->dispatchNodes.size() - 1));
}

bool Window::focusPaintedSince(std::size_t mark) const
{
    if (!m_building || m_focused == 0)
        return false;
    const auto &nodes = m_building->dispatchNodes;
    for (std::size_t i = mark; i < nodes.size(); ++i) {
        if (nodes[i].focusId == m_focused)
            return true;
    }
    return false;
}

void Window::popDispatchNode()
{
    if (m_dispatchStack.size() > 1)
        m_dispatchStack.pop_back();
}

void Window::onKeyEvent(KeyListener listener)
{
    if (m_building)
        m_building->keyListeners.push_back(KeyListenerEntry { m_dispatchStack.back(), listener });
}

void Window::onLongPress(HitboxId hitbox, LongPressListener listener)
{
    if (m_building && hitbox)
        m_building->longPressListeners.push_back(Frame::LongPressEntry{hitbox, listener});
}

void Window::onDrag(HitboxId hitbox, DragOverListener over, DropListener drop)
{
    if (m_building)
        m_building->dropTargets.push_back(Frame::DropEntry{hitbox, over, drop});
}

DropAction Window::dragOver(Point position)
{
    if (!m_dragOffer)
        return DropAction::None;
    return m_app.update([&] {
        const Frame &f = rendered();
        for (HitboxId h : hitsAt(f, position))
            for (const Frame::DropEntry &e : f.dropTargets)
                if (e.hitbox == h)
                    if (const DropAction a = e.over(*m_dragOffer, position, *this, m_app); a != DropAction::None)
                        return a;
        return DropAction::None;
    });
}

bool Window::drop(Point position, const DragData &data, DropAction action)
{
    m_dragOffer.reset();
    return m_app.update([&] {
        const Frame &f = rendered();
        for (HitboxId h : hitsAt(f, position))
            for (const Frame::DropEntry &e : f.dropTargets)
                if (e.hitbox == h && e.drop && e.drop(data, action, position, *this, m_app))
                    return true;
        return false;
    });
}

void Window::onAction(std::u16string_view action, ActionListener listener)
{
    if (m_building)
        m_building->actionListeners.push_back(
                ActionListenerEntry { m_dispatchStack.back(), std::u16string(action), listener });
}

void Window::handleInput(const FocusHandle &focus, InputHandler *handler)
{
    if (m_building && focus && focus.id() == m_focused) {
        m_building->inputFocus = focus.id();
        m_building->inputHandler = handler;
    }
}

InputHandler *Window::inputHandler() const
{
    const Frame &f = rendered();
    return (f.inputHandler && f.inputFocus == m_focused && m_focused != 0) ? f.inputHandler : nullptr;
}

void Window::focus(const FocusHandle &handle)
{
    if (handle.id() == m_focused)
        return;
    m_focused = handle.id();
    m_pendingKeys.clear();
    refresh();
    if (m_platform)
        m_platform->inputStateChanged();
}

void Window::blur()
{
    if (m_focused == 0)
        return;
    m_focused = 0;
    m_pendingKeys.clear();
    refresh();
    if (m_platform)
        m_platform->inputStateChanged();
}

std::vector<int> Window::focusPath(const Frame &frame) const
{
    std::vector<int> path;
    int node = 0;
    if (m_focused != 0) {
        for (int i = int(frame.dispatchNodes.size()) - 1; i >= 0; --i) {
            if (frame.dispatchNodes[std::size_t(i)].focusId == m_focused) {
                node = i;
                break;
            }
        }
    }
    for (int n = node; n >= 0; n = frame.dispatchNodes.empty() ? -1 : frame.dispatchNodes[std::size_t(n)].parent)
        path.push_back(n);
    std::reverse(path.begin(), path.end());
    if (frame.dispatchNodes.empty())
        path.clear();
    return path;
}

bool Window::focusWithin(std::uint64_t focusId) const
{
    if (focusId == 0 || m_focused == 0)
        return false;
    const Frame &f = rendered();
    for (int n : focusPath(f)) {
        if (f.dispatchNodes[std::size_t(n)].focusId == focusId)
            return true;
    }
    return false;
}

bool Window::dispatchActionAlong(const std::vector<int> &path, std::size_t fromDepth, std::u16string_view action)
{
    const Frame &f = rendered();
    for (std::size_t d = fromDepth + 1; d-- > 0;) {
        const int node = path[d];
        for (auto it = f.actionListeners.rbegin(); it != f.actionListeners.rend(); ++it) {
            if (it->node == node && it->action == action) {
                it->listener(*this, m_app);
                return true;
            }
        }
    }
    return false;
}

bool Window::dispatchAction(std::u16string_view action)
{
    return m_app.update([&] {
        const std::vector<int> path = focusPath(rendered());
        return !path.empty() && dispatchActionAlong(path, path.size() - 1, action);
    });
}

bool Window::dispatchKey(const PlatformInput &input)
{
    if (const auto *m = std::get_if<ModifiersChangedEvent>(&input)) {
        m_modifiers = m->modifiers;
        return false;
    }
    const Frame &f = rendered();
    const std::vector<int> path = focusPath(f);
    if (path.empty())
        return false;
    m_propagate = true;
    for (std::size_t d = 0; d < path.size() && m_propagate; ++d) {
        for (const KeyListenerEntry &l : f.keyListeners) {
            if (l.node == path[d]) {
                l.listener(input, DispatchPhase::Capture, *this, m_app);
                if (!m_propagate)
                    break;
            }
        }
    }
    for (std::size_t d = path.size(); d-- > 0 && m_propagate;) {
        for (auto it = f.keyListeners.rbegin(); it != f.keyListeners.rend(); ++it) {
            if (it->node == path[d]) {
                it->listener(input, DispatchPhase::Bubble, *this, m_app);
                if (!m_propagate)
                    break;
            }
        }
    }
    if (!m_propagate)
        return true;
    const auto *down = std::get_if<KeyDownEvent>(&input);
    if (!down)
        return false;
    m_modifiers = down->keystroke.modifiers;

    // Key bindings: the deepest key context first, the global bindings last.
    auto tryBindings = [&](const std::vector<Keystroke> &typed, bool &pending) -> bool {
        const Keymap &keymap = m_app.keymap();
        for (std::size_t d = path.size(); d-- > 0;) {
            const DispatchNode &node = f.dispatchNodes[std::size_t(path[d])];
            if (node.keyContext.empty())
                continue;
            const Keymap::Result r = keymap.match(typed, node.keyContext);
            if (r.match == Keymap::Match::Complete) {
                m_pendingKeys.clear();
                if (dispatchActionAlong(path, d, r.binding->action))
                    return true;
            } else if (r.match == Keymap::Match::Pending) {
                pending = true;
            }
        }
        const Keymap::Result r = keymap.match(typed, {});
        if (r.match == Keymap::Match::Complete) {
            m_pendingKeys.clear();
            if (dispatchActionAlong(path, path.size() - 1, r.binding->action))
                return true;
        } else if (r.match == Keymap::Match::Pending) {
            pending = true;
        }
        return false;
    };
    m_pendingKeys.push_back(down->keystroke);
    bool pending = false;
    if (tryBindings(m_pendingKeys, pending))
        return true;
    if (!pending && m_pendingKeys.size() > 1) {
        // The sequence broke off: the last keystroke on its own.
        m_pendingKeys.assign(1, down->keystroke);
        if (tryBindings(m_pendingKeys, pending))
            return true;
    }
    if (pending)
        return true;
    m_pendingKeys.clear();

    // Text for the focused element's input handler.
    const Modifiers &mods = down->keystroke.modifiers;
    if (!down->keystroke.keyChar.empty() && !mods.control && !mods.platform) {
        if (InputHandler *handler = inputHandler()) {
            handler->replaceText(std::nullopt, down->keystroke.keyChar);
            return true;
        }
    }
    return false;
}

namespace {

// Where the pointer is after `input`: over nothing once it left or its press was cancelled.
Point pointerAfter(const PlatformInput &input)
{
    const auto *up = std::get_if<MouseUpEvent>(&input);
    if (std::holds_alternative<MouseExitEvent>(input) || (up && up->cancelled))
        return Point{-1e9f, -1e9f};
    return positionOf(input);
}

// Whether `input` is the window's: a wheel or a pinch only when something used it (a container
// scrolled, a listener stopped it) — one nobody used goes on to what holds the window, the page
// around an embedded view scrolls —; a press or a release when something under it takes presses
// (not an element that only follows the pointer: a toast's body leaves the list under it
// clickable); a move when it is over a hitbox.
bool takenByWindow(const PlatformInput &input, bool overHitbox, bool overPressTaker, bool stopped)
{
    if (stopped)
        return true;
    if (std::holds_alternative<ScrollWheelEvent>(input) || std::holds_alternative<PinchEvent>(input))
        return false;
    if (std::holds_alternative<MouseDownEvent>(input) || std::holds_alternative<MouseUpEvent>(input))
        return overPressTaker;
    return overHitbox;
}

} // namespace

bool Window::dispatchMouse(const PlatformInput &input)
{
    Frame &f = rendered();
    m_mouse = pointerAfter(input);
    std::visit(
            [&](const auto &e) {
                if constexpr (requires { e.modifiers; })
                    m_modifiers = e.modifiers;
            },
            input);
    const std::vector<HitboxId> before = f.hitTest;
    computeHitTest(f, m_mouse);
    if (before != f.hitTest)
        refresh(); // hover styles
    m_propagate = true;
    for (std::size_t i = 0; i < f.mouseListeners.size() && m_propagate; ++i)
        f.mouseListeners[i](input, DispatchPhase::Capture, *this, m_app);
    for (std::size_t i = f.mouseListeners.size(); i-- > 0 && m_propagate;)
        f.mouseListeners[i](input, DispatchPhase::Bubble, *this, m_app);
    updateCursor();
    const bool overPressTaker = std::any_of(f.hitTest.begin(), f.hitTest.end(),
                                            [&f](HitboxId id) { return f.hitboxes[id - 1].takesPress; });
    return takenByWindow(input, !f.hitTest.empty(), overPressTaker, !m_propagate);
}

// A pinch's step to the elements under its center; it ends a fling, and fingers' leave no hover.
bool Window::dispatchPinch(const PinchEvent &pinch)
{
    stopFling();
    const bool taken = dispatchMouse(pinch);
    if (pinch.pointer != PointerKind::Mouse)
        dispatchMouse(MouseExitEvent{pinch.position, pinch.modifiers});
    return taken;
}

bool Window::dispatchInput(const PlatformInput &input)
{
    if (!m_platform)
        return false;
    // A key for an element focused since the drawn frame (focus() and then a key before the frame
    // came): that frame first, so the key goes along the new focus's path to its own listeners.
    if (!isMouseEvent(input) && !focusDrawn())
        draw();
    m_defaultPrevented = false;
    return m_app.update([&] {
        if (!isMouseEvent(input))
            return dispatchKey(input);
        // Fingers and pens go through the touch gesture; any other press or a wheel ends a fling.
        if (isTouchInput(input))
            return dispatchTouch(input);
        if (const auto *pinch = std::get_if<PinchEvent>(&input))
            return dispatchPinch(*pinch);
        if (std::holds_alternative<MouseDownEvent>(input) || std::holds_alternative<ScrollWheelEvent>(input))
            stopFling();
        return dispatchMouse(input);
    });
}

// --- painting

void Window::paintQuad(Rect bounds, const std::optional<Background> &background, Edges borderWidths, Color borderColor,
        Corners cornerRadii)
{
    if (!m_building)
        return;
    const bool hasBackground = background && !background->isTransparent();
    const bool hasBorder = !borderWidths.isZero() && !borderColor.isTransparent();
    if (!hasBackground && !hasBorder)
        return;
    const Rect device = bounds.scaled(m_scale).snapped();
    if (device.isEmpty())
        return;
    Quad q;
    q.bounds = device;
    q.mask = deviceMask();
    if (!q.bounds.intersects(q.mask.bounds))
        return;
    if (hasBackground) {
        q.background = *background;
        q.background.color = faded(q.background.color);
        q.background.color2 = faded(q.background.color2);
    } else {
        q.background = Background::solid(transparent());
    }
    q.borderColor = hasBorder ? faded(borderColor) : transparent();
    q.borderWidths = hasBorder ? borderWidths * m_scale : Edges {};
    q.cornerRadii = (cornerRadii * m_scale).clampedTo(device.size);
    m_building->scene.insert(q);
}

void Window::paintShadows(Rect bounds, Corners cornerRadii, std::span<const BoxShadow> shadows)
{
    if (!m_building)
        return;
    for (const BoxShadow &s : shadows) {
        if (s.color.isTransparent())
            continue;
        Rect r = bounds.translated(s.offset);
        r = s.spreadRadius >= 0 ? r.dilated(s.spreadRadius) : r.inset(Edges::all(-s.spreadRadius));
        Corners radii = cornerRadii;
        radii.topLeft = std::max(0.0f, radii.topLeft + s.spreadRadius);
        radii.topRight = std::max(0.0f, radii.topRight + s.spreadRadius);
        radii.bottomRight = std::max(0.0f, radii.bottomRight + s.spreadRadius);
        radii.bottomLeft = std::max(0.0f, radii.bottomLeft + s.spreadRadius);
        Shadow shadow;
        shadow.bounds = r.scaled(m_scale);
        shadow.mask = deviceMask();
        shadow.cornerRadii = (radii * m_scale).clampedTo(shadow.bounds.size);
        shadow.color = faded(s.color);
        shadow.blurRadius = s.blurRadius * m_scale;
        if (primitiveBounds(Primitive(shadow)).intersects(shadow.mask.bounds))
            m_building->scene.insert(shadow);
    }
}

void Window::paintGlyph(FaceId face, std::uint32_t glyph, float fontSize, Point baselineOrigin, Color color)
{
    if (!m_building || fontSize <= 0)
        return;
    const Point device = baselineOrigin * m_scale;
    const float ix = std::floor(device.x);
    const int subpixel = std::clamp(int((device.x - ix) * 4), 0, 3);
    // floor(y + ½) rather than std::round (no SSE4.1 roundf in glibc): halves round up, also below 0.
    const float iy = std::floor(device.y + 0.5f);
    const std::optional<GlyphImage> image
            = m_app.textSystem().glyph(m_app.atlas(), face, glyph, fontSize * m_scale, subpixel);
    if (image)
        insertGlyph(*image, ix, iy, color, deviceMask());
}

void Window::insertGlyph(const GlyphImage &image, float ix, float iy, Color color, const ContentMask &mask)
{
    if (image.tile.isEmpty())
        return;
    const Rect bounds = Rect::fromXYWH(ix + float(image.left), iy + float(image.top), float(image.tile.width),
                                       float(image.tile.height));
    if (!bounds.intersects(mask.bounds))
        return;
    if (image.color) {
        ColorSprite s;
        s.bounds = bounds;
        s.mask = mask;
        s.tile = image.tile;
        s.opacity = opacity() * color.a;
        m_building->scene.insert(s);
    } else {
        MonochromeSprite s;
        s.bounds = bounds;
        s.mask = mask;
        s.color = faded(color);
        s.tile = image.tile;
        m_building->scene.insert(s);
    }
}

namespace {

const TextPaintStyle &paintStyleOf(std::span<const TextPaintStyle> styles, std::uint32_t index)
{
    static const TextPaintStyle kDefault;
    if (styles.empty())
        return kDefault;
    return styles[std::min<std::size_t>(index, styles.size() - 1)];
}

} // namespace

void Window::paintText(const TextLayout &layout, Point origin, std::span<const TextPaintStyle> styles)
{
    paintTextBackgrounds(layout, origin, styles);
    paintTextGlyphs(layout, origin, styles);
}

void Window::paintTextBackgrounds(const TextLayout &layout, Point origin, std::span<const TextPaintStyle> styles)
{
    if (!m_building)
        return;
    // One shape per line for each run of adjacent runs with equal backgrounds (style.h).
    const std::vector<LaidOutRun> &runs = layout.runs();
    const Rect mask = contentMask();
    for (std::size_t i = 0; i < runs.size();) {
        const std::optional<TextBackground> &background = paintStyleOf(styles, runs[i].styleIndex).background;
        std::size_t j = i + 1;
        if (!background || background->color.isTransparent()) {
            i = j;
            continue;
        }
        while (j < runs.size() && runs[j].start == runs[j - 1].end
                && paintStyleOf(styles, runs[j].styleIndex).background == background)
            ++j;
        const TextBackground &bg = *background;
        for (const LineRect &piece : layout.glyphRects(Range { runs[i].start, runs[j - 1].end })) {
            const TextLine &line = layout.lines()[std::size_t(piece.line)];
            if (origin.y + line.top > mask.bottom() || origin.y + line.top + line.height < mask.top())
                continue; // off screen: a long paragraph in a scrolled list
            float top = bg.extent == TextBackgroundExtent::Line ? line.top : piece.rect.top();
            float bottom = bg.extent == TextBackgroundExtent::Line ? line.top + line.height : piece.rect.bottom();
            top += bg.inset;
            bottom -= bg.inset;
            if (bottom - top < 1) {
                // Never thinner than a pixel (an inset as large as the glyphs).
                const float middle = (top + bottom) / 2;
                top = middle - 0.5f;
                bottom = middle + 0.5f;
            }
            // (piece.rect is where the layout aligned its line.)
            const Rect r = Rect::fromLTRB(origin.x + piece.rect.left() - bg.paddingX, origin.y + top,
                    origin.x + piece.rect.right() + bg.paddingX, origin.y + bottom);
            paintQuad(r, Background::solid(bg.color), {}, transparent(), Corners::all(bg.pill ? 1e6f : bg.radius));
        }
        i = j;
    }
}

void Window::paintTextGlyphs(const TextLayout &layout, Point origin, std::span<const TextPaintStyle> styles)
{
    if (!m_building)
        return;
    auto styleOf = [&](std::uint32_t index) -> const TextPaintStyle & { return paintStyleOf(styles, index); };
    const Rect mask = contentMask();
    const auto &glyphs = layout.glyphs();
    const FontCollection &fonts = m_app.textSystem().fonts();
    // The glyphs' tiles found when this layout was last drawn (TextLayout::PaintCache), found again
    // after the atlas dropped tiles, at another scale, or every kRefreshFrames frames — well inside
    // the atlas's idle limit (collectGarbage(256)), so the tiles drawn from here stay in use.
    constexpr std::uint64_t kRefreshFrames = 128;
    Atlas &atlas = m_app.atlas();
    TextLayout::PaintCache &cache = layout.paintCache();
    if (cache.atlas != &atlas || cache.evictions != atlas.evictions() || cache.scale != m_scale
        || atlas.frame() - cache.frame >= kRefreshFrames || cache.glyphs.size() != glyphs.size()) {
        cache.atlas = &atlas;
        cache.evictions = atlas.evictions();
        cache.scale = m_scale;
        cache.frame = atlas.frame();
        cache.glyphs.assign(glyphs.size(), {});
    }
    // Runs of one style on a line: glyphs, then decorations.
    struct Segment {
        std::uint32_t style;
        float x0;
        float x1;
        FaceId face;
        float fontSize;
        float shift; // the run's baseline shift (decorations follow a raised or lowered run)
    };
    std::vector<Segment> segments;              // one line's, the vector kept for the next
    const ContentMask glyphMask = deviceMask(); // the same for every glyph: nothing here clips
    for (const TextLine &line : layout.lines()) {
        const float top = origin.y + line.top;
        if (top > mask.bottom() || top + line.height < mask.top())
            continue; // off screen: a long paragraph in a scrolled list
        const std::uint32_t end = line.firstGlyph + line.glyphCount;

        // The baseline shift of the run a cluster is in.
        const std::vector<LaidOutRun> &runs = layout.runs();
        auto shiftAt = [&runs](int cluster) {
            auto it = std::upper_bound(runs.begin(), runs.end(), cluster,
                    [](int c, const LaidOutRun &r) { return c < r.end; });
            return it == runs.end() ? 0.0f : it->baselineShift;
        };
        segments.clear();
        for (std::uint32_t i = line.firstGlyph; i < end; ++i) {
            const PositionedGlyph &g = glyphs[i];
            const float x = g.position.x;
            if (segments.empty() || segments.back().style != g.styleIndex) {
                if (!segments.empty())
                    segments.back().x1 = x;
                segments.push_back(Segment { g.styleIndex, x, x, g.face, g.fontSize, shiftAt(g.cluster) });
            }
        }
        // (A truncated paragraph's last line: under its ellipsis too.)
        const bool clamped = layout.truncated() && &line == &layout.lines().back();
        if (!segments.empty())
            segments.back().x1 = std::max(segments.back().x0, clamped ? line.x + line.width
                                                                      : layout.caretX(line.end, CaretAffinity::Upstream));
        for (std::uint32_t i = line.firstGlyph; i < end; ++i) {
            const PositionedGlyph &g = glyphs[i];
            if (g.fontSize <= 0)
                continue;
            const Point device = Point{origin.x + g.position.x, origin.y + g.position.y} * m_scale;
            const float ix = std::floor(device.x);
            const int subpixel = std::clamp(int((device.x - ix) * 4), 0, 3);
            const float iy = std::floor(device.y + 0.5f);
            TextLayout::PaintedGlyph &painted = cache.glyphs[i];
            if (painted.subpixel != subpixel) {
                const std::optional<GlyphImage> image =
                        m_app.textSystem().glyph(atlas, g.face, g.glyph, g.fontSize * m_scale, subpixel);
                if (!image)
                    continue; // not remembered: looked up again next time
                painted = {image->tile, image->left, image->top, std::int8_t(subpixel), image->color};
            }
            insertGlyph(GlyphImage{painted.tile, painted.left, painted.top, painted.color}, ix, iy,
                        styleOf(g.styleIndex).color, glyphMask);
        }
        for (const Segment &s : segments) {
            const TextPaintStyle &style = styleOf(s.style);
            if (!style.underline && !style.strikethrough && !style.overline)
                continue;
            const FontMetrics metrics = fonts.metrics(s.face);
            const float baseline = origin.y + line.baseline - s.shift;
            if (style.overline) {
                const float thickness = std::max(1.0f, metrics.underlineThickness * s.fontSize);
                paintQuad(Rect::fromXYWH(origin.x + s.x0, baseline - metrics.ascent * s.fontSize, s.x1 - s.x0, thickness),
                        Background::solid(style.color), {}, transparent(), {});
            }
            if (style.underline) {
                const UnderlineStyle &u = *style.underline;
                const float thickness = std::max(u.thickness, metrics.underlineThickness * s.fontSize);
                const Color color = u.color.isTransparent() ? style.color : u.color;
                paintUnderline({ origin.x + s.x0, baseline + std::max(1.0f, metrics.underlinePosition * s.fontSize) },
                        s.x1 - s.x0, thickness, color, u.wavy);
            }
            if (style.strikethrough) {
                const float thickness = std::max(1.0f, metrics.strikeoutThickness * s.fontSize);
                const float y = baseline - (metrics.strikeoutPosition > 0 ? metrics.strikeoutPosition : 0.3f) * s.fontSize;
                paintQuad(Rect::fromXYWH(origin.x + s.x0, y - thickness / 2, s.x1 - s.x0, thickness),
                        Background::solid(style.color), {}, transparent(), {});
            }
        }
    }
}

void Window::paintPicture(Rect bounds, Corners cornerRadii, std::shared_ptr<const ImageData> image, float opacity_,
        bool grayscale)
{
    if (!m_building || !image || image->width <= 0 || image->height <= 0)
        return;
    Picture p;
    p.bounds = bounds.scaled(m_scale);
    p.mask = deviceMask();
    if (!p.bounds.intersects(p.mask.bounds))
        return;
    p.cornerRadii = (cornerRadii * m_scale).clampedTo(p.bounds.size);
    p.image = std::move(image);
    p.opacity = opacity_ * opacity();
    p.grayscale = grayscale;
    m_building->scene.insert(std::move(p));
}

void Window::insertPath(PathBuilder &&builder, Color color)
{
    if (!m_building)
        return;
    PathPrimitive path = std::move(builder).build(faded(color), deviceMask());
    if (path.points.size() >= 3 && path.bounds.intersects(path.mask.bounds))
        m_building->scene.insert(std::move(path));
}

void Window::fillPath(const VectorPath &path, const PathTransform &t, Color color)
{
    if (!m_building || path.isEmpty())
        return;
    const PathTransform device{t.scale * m_scale, t.offset * m_scale};
    PathBuilder builder;
    fillContours(path.flatten(device), builder);
    insertPath(std::move(builder), color);
}

void Window::strokePath(const VectorPath &path, const PathTransform &t, const StrokeStyle &style, Color color)
{
    if (!m_building || path.isEmpty())
        return;
    const float k = t.scale * m_scale;
    const PathTransform device{k, t.offset * m_scale};
    StrokeStyle scaled = style;
    scaled.width *= k;
    for (float &d : scaled.dashes)
        d *= k;
    scaled.dashOffset *= k;
    PathBuilder builder;
    strokeContours(path.flatten(device), scaled, builder);
    insertPath(std::move(builder), color);
}

void Window::paintIcon(const VectorIcon &icon, Rect bounds, Color color)
{
    if (!m_building)
        return;
    const float side = std::round(std::min(bounds.width(), bounds.height()) * m_scale);
    if (!(side > 0))
        return;
    // Whole device pixels: the outline made for this size is reused, wherever the icon is.
    const Point origin{std::round((bounds.left() + bounds.width() / 2) * m_scale - side / 2),
                       std::round((bounds.top() + bounds.height() / 2) * m_scale - side / 2)};
    const ContentMask mask = deviceMask();
    if (!Rect{origin, {side, side}}.intersects(mask.bounds))
        return;
    const std::shared_ptr<const VectorIcon::Outline> outline = icon.outline(side);
    for (const PathPrimitive *shape : {&outline->fill, &outline->stroke}) {
        if (shape->points.size() < 3)
            continue;
        PathPrimitive p = *shape;
        for (Point &pt : p.points)
            pt += origin;
        p.bounds = p.bounds.translated(origin);
        p.color = faded(color);
        p.mask = mask;
        if (p.bounds.intersects(mask.bounds))
            m_building->scene.insert(std::move(p));
    }
}

void Window::paintUnderline(Point origin, float width, float thickness, Color color, bool wavy)
{
    if (!m_building || width <= 0)
        return;
    Underline u;
    const float height = wavy ? thickness * 3 : thickness;
    u.bounds = Rect::fromXYWH(origin.x, origin.y, width, height).scaled(m_scale);
    u.mask = deviceMask();
    u.color = faded(color);
    u.thickness = thickness * m_scale;
    u.wavy = wavy;
    if (u.bounds.intersects(u.mask.bounds))
        m_building->scene.insert(u);
}

} // namespace brulion::atrament
