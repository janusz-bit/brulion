#include "graphview.h"

#include "lookmap.h"

#include "graphmodel.h"
#include "renderedspans.h"
#include "scene/vectorpath.h"
#include "text/textsystem.h"

#include <QCoreApplication>

#include <algorithm>
#include <cmath>

namespace brulion::views::atr {

namespace at = brulion::atrament;
namespace gf = planning::graphframe;
using planning::GraphModel;
using editor::atr::u16View;
using namespace Qt::StringLiterals;

namespace {

constexpr ColorField<GraphLook> kColors[] = {
        {"background", &GraphLook::background}, {"edge", &GraphLook::edge},
        {"highlight", &GraphLook::highlight},   {"page", &GraphLook::page},
        {"journal", &GraphLook::journal},       {"tag", &GraphLook::tag},
        {"missing", &GraphLook::missing},       {"focus", &GraphLook::focus},
        {"label", &GraphLook::label},           {"labelBackground", &GraphLook::labelBackground},
        {"today", &GraphLook::today},           {"lit", &GraphLook::lit}};
constexpr SizeField<GraphLook> kSizes[] = {{"textSize", &GraphLook::textSize},
                                           {"labelZoom", &GraphLook::labelZoom},
                                           {"fitTop", &GraphLook::fitTop},
                                           {"fitBottom", &GraphLook::fitBottom}};

// The order the discs are drawn in, by kind (GraphItem's).
constexpr GraphModel::Kind kDrawOrder[] = {GraphModel::Kind::Journal, GraphModel::Kind::Page, GraphModel::Kind::Tag,
                                           GraphModel::Kind::Missing};
// A label's text is cut at this width with "…" (GraphItem's kLabelMaxWidth).
constexpr float kLabelMaxWidth = 220;
// The new look's ring of Ground around a dot (px): the dot stands clear of the lines under it.
constexpr float kGroundRing = 1.5f;

at::Point point(QPointF p)
{
    return {float(p.x()), float(p.y())};
}

constexpr FlagField<GraphLook> kFlags[] = {{"touch", &GraphLook::touch}, {"newLook", &GraphLook::newLook}};

} // namespace

GraphLook GraphLook::fromMap(const QVariantMap &map)
{
    GraphLook look = lookFrom(map, kColors, kSizes, kFlags);
    look.todayDate = QDate::fromString(map.value(u"todayDate"_s).toString(), Qt::ISODate);
    return look;
}

LinkGraphView::LinkGraphView(at::Context<LinkGraphView> &cx, GraphModel *model)
    : m_model(model)
{
    if (!model)
        return;
    at::App *app = &cx.app();
    const at::EntityId id = cx.entityId();
    auto redraw = [app, id](bool structure) {
        return [app, id, structure] {
            app->updateEntity<LinkGraphView>(id, [structure](LinkGraphView &v, at::Context<LinkGraphView> &c) {
                if (structure) // (new nodes: indices and titles of another graph)
                    v.m_labelLayouts.clear();
                c.notify();
            });
        };
    };
    m_connections.push_back(QObject::connect(model, &GraphModel::structureChanged, model, redraw(true)));
    m_connections.push_back(QObject::connect(model, &GraphModel::positionsChanged, model, redraw(false)));
    m_connections.push_back(QObject::connect(model, &GraphModel::settlingChanged, model, redraw(false)));
}

LinkGraphView::~LinkGraphView()
{
    for (const QMetaObject::Connection &c : m_connections)
        QObject::disconnect(c);
}

void LinkGraphView::setLook(GraphLook look, at::Context<LinkGraphView> &cx)
{
    m_look = std::move(look);
    m_labelLayouts.clear();
    cx.notify();
}

QString LinkGraphView::idOf(int node) const
{
    return m_model && node >= 0 && node < m_model->nodeCount() ? m_model->nodes().at(node).id : QString();
}

gf::Fit LinkGraphView::fit() const
{
    return {m_look.fitTop, m_look.fitBottom, gf::Fit{}.minZoom, gf::Fit{}.maxZoom};
}

std::optional<at::Rect> LinkGraphView::nodeBounds(int i) const
{
    if (i < 0 || std::size_t(i) >= m_discs.size() || m_discs[std::size_t(i)].width() <= 0)
        return std::nullopt;
    return m_discs[std::size_t(i)];
}

at::AnyElement LinkGraphView::render(at::Window &window, at::Context<LinkGraphView> &cx)
{
    if (!m_focus)
        m_focus = cx.newFocusHandle();
    if (window.focusedId() == 0)
        m_focus.focus(window);
    LinkGraphView *self = this;
    const at::EntityId id = cx.entityId();
    auto update = [id](at::App &a, auto f) { a.updateEntity<LinkGraphView>(id, f); };
    const int pages = m_model ? m_model->nodeCount() : 0;
    const QString name = QCoreApplication::translate("GraphView", "Link graph: %n pages", nullptr, pages);
    return at::div()
            .id(u"graph")
            .sizeFull()
            .bg(m_look.background)
            .role(at::Role::Image)
            .ariaLabel(u16View(name))
            .trackFocus(m_focus)
            .cursorPointer()
            .onMouseDown(at::MouseButton::Left,
                         [update](const at::MouseDownEvent &e, at::Window &, at::App &a) {
                             update(a, [&](LinkGraphView &v, at::Context<LinkGraphView> &) { v.press(e.position); });
                         })
            .onMouseMove([update](const at::MouseMoveEvent &e, at::Window &, at::App &a) {
                update(a, [&](LinkGraphView &v, at::Context<LinkGraphView> &c) {
                    v.move(e.position, e.pressedButton.has_value(), c);
                });
            })
            .onMouseUp(at::MouseButton::Left,
                       [update](const at::MouseUpEvent &, at::Window &, at::App &a) {
                           update(a, [](LinkGraphView &v, at::Context<LinkGraphView> &c) { v.release(c); });
                       })
            .onScrollWheel([update](const at::ScrollWheelEvent &e, at::Window &w, at::App &a) {
                update(a, [&](LinkGraphView &v, at::Context<LinkGraphView> &c) { v.wheel(e, c); });
                w.stopPropagation();
            })
            // Two fingers (a touchpad's zoom gesture): the camera zoomed at their centre, step by step.
            .onPinch([update](const at::PinchEvent &e, at::Window &w, at::App &a) {
                update(a, [&](LinkGraphView &v, at::Context<LinkGraphView> &c) {
                    v.zoomBy(e.scale, v.local(e.position));
                    c.notify();
                });
                w.stopPropagation();
            })
            .onKeyDown([update](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                update(a, [&](LinkGraphView &v, at::Context<LinkGraphView> &c) {
                    if (v.keyDown(e.keystroke, c))
                        w.stopPropagation();
                });
            })
            .child(at::canvas([self](at::Rect b, at::Window &w, at::App &a) { self->paint(b, w, a); })
                           .absolute()
                           .inset(0));
}

// A frame as GraphItem's QPainter renderer paints it: the background, the edges, the discs, the
// rings, the labels (none while the layout settles).
void LinkGraphView::paint(at::Rect bounds, at::Window &window, at::App &app)
{
    m_bounds = bounds;
    m_discs.clear();
    m_labels = 0;
    if (!m_model || m_model->nodeCount() == 0 || m_model->settling())
        return;
    if (m_autoFit)
        m_camera = gf::fitCamera(m_model->bounds(), size(), fit());
    const gf::Frame f = gf::frameOf(*m_model, m_camera, size(), m_hovered, m_selected);
    m_discs.assign(std::size_t(f.n), at::Rect{});
    for (int i = 0; i < f.n; ++i) {
        const float r = float(gf::discRadius(m_model->nodes().at(i), m_camera.zoom));
        const at::Point c = point(f.pos[std::size_t(i)]);
        if (f.visible[std::size_t(i)])
            m_discs[std::size_t(i)] = at::Rect::fromXYWH(bounds.left() + c.x - r, bounds.top() + c.y - r, 2 * r, 2 * r);
    }
    paintEdges(window, f);
    paintDiscs(window, f);
    paintRings(window, f);
    paintLabels(window, app, f);
}

void LinkGraphView::paintEdges(at::Window &window, const gf::Frame &f) const
{
    at::VectorPath normal;
    at::VectorPath strong;
    for (const auto &[a, b] : m_model->edges()) {
        if (a >= f.n || b >= f.n)
            continue;
        at::VectorPath &path = f.dimming && (a == f.hl || b == f.hl) ? strong : normal;
        path.moveTo(point(f.pos[std::size_t(a)]));
        path.lineTo(point(f.pos[std::size_t(b)]));
    }
    const float width = float(gf::edgeWidthAt(m_camera.zoom));
    const at::PathTransform t{1, {m_bounds.left(), m_bounds.top()}};
    at::StrokeStyle style;
    style.width = width;
    window.strokePath(normal, t, style, f.dimming ? m_look.edge.fadedBy(0.45f) : m_look.edge);
    style.width = width * 1.7f;
    window.strokePath(strong, t, style, m_look.highlight);
}

at::Color LinkGraphView::kindColor(GraphModel::Kind kind) const
{
    return gf::kindColor(kind, m_look.page, m_look.journal, m_look.tag, m_look.missing);
}

// The discs grouped by kind, the dimmed ones first (GraphItem's two passes).
void LinkGraphView::paintDiscs(at::Window &window, const gf::Frame &f) const
{
    for (int pass = 0; pass < 2; ++pass) {
        const bool dimPass = pass == 0;
        if (dimPass && !f.dimming)
            continue;
        // (Not dimmed while a node is highlighted: lit.)
        const bool lit = f.dimming != dimPass;
        for (const GraphModel::Kind kind : kDrawOrder)
            for (int i = 0; i < f.n; ++i)
                if (m_model->nodes().at(i).kind == kind && (!f.dimming || (f.hood[std::size_t(i)] == 0) == dimPass))
                    paintDisc(window, i, kind, dimPass, lit);
    }
}

// A node's colour: its kind's; the new look's today's daily note in the today colour, a lit page
// (the highlight's neighbourhood) in the lit one.
at::Color LinkGraphView::discColor(int i, GraphModel::Kind kind, bool lit) const
{
    if (!m_look.newLook)
        return kindColor(kind);
    const QDate &date = m_model->nodes().at(i).date;
    if (!date.isNull() && date == m_look.todayDate)
        return m_look.today;
    const bool page = kind == GraphModel::Kind::Page || kind == GraphModel::Kind::Journal;
    return lit && page ? m_look.lit : kindColor(kind);
}

// A node's disc (a missing page's a ring; the new look's ringed in Ground), dimmed or lit.
void LinkGraphView::paintDisc(at::Window &window, int i, GraphModel::Kind kind, bool dimmed, bool lit) const
{
    const at::Rect &disc = m_discs[std::size_t(i)];
    if (disc.width() <= 0)
        return;
    const at::Color c = dimmed ? discColor(i, kind, false).fadedBy(0.28f) : discColor(i, kind, lit);
    const at::Corners round = at::Corners::all(disc.width() / 2);
    if (kind != GraphModel::Kind::Missing) {
        if (m_look.newLook) {
            const at::Rect ring = at::Rect::fromLTRB(disc.left() - kGroundRing, disc.top() - kGroundRing,
                                                     disc.right() + kGroundRing, disc.bottom() + kGroundRing);
            window.paintQuad(ring, at::Background::solid(m_look.background), {}, {},
                             at::Corners::all(ring.width() / 2));
        }
        window.paintQuad(disc, at::Background::solid(c), {}, {}, round);
        return;
    }
    const float ring = float(std::clamp(m_camera.zoom * 1.4, 1.0, 2.0));
    window.paintQuad(disc, at::Background::solid(m_look.background), at::Edges::all(ring), c, round);
}

// The local graph's centre's ring and the highlighted node's.
void LinkGraphView::paintRings(at::Window &window, const gf::Frame &f) const
{
    auto ring = [&](int i, at::Color c, float gap) {
        if (i < 0 || std::size_t(i) >= m_discs.size() || m_discs[std::size_t(i)].width() <= 0)
            return;
        const at::Rect d = m_discs[std::size_t(i)];
        const at::Rect r = at::Rect::fromLTRB(d.left() - gap, d.top() - gap, d.right() + gap, d.bottom() + gap);
        window.paintQuad(r, std::nullopt, at::Edges::all(2), c, at::Corners::all(r.width() / 2));
    };
    ring(f.focus, m_look.focus, 3);
    ring(f.hl, m_look.highlight, 2.5f);
}

std::shared_ptr<const at::TextLayout> LinkGraphView::labelLayout(at::App &app, int node)
{
    if (const auto it = m_labelLayouts.constFind(node); it != m_labelLayouts.cend())
        return it.value();
    at::FontCollection &fonts = app.textSystem().fonts();
    at::FaceId face = fonts.match(m_look.uiFamily, at::FontWeight{at::FontWeight::Normal});
    if (face == at::kNoFace)
        face = fonts.faceCount() > 0 ? 0 : at::kNoFace;
    auto layoutOf = [&](const QString &text) {
        at::FontRun run;
        run.length = int(text.size());
        run.face = face;
        run.fontSize = m_look.textSize;
        return app.textSystem().layout(u16View(text), std::span<const at::FontRun>(&run, 1), at::ParagraphStyle{});
    };
    // The title, cut with "…" at the label's width (QFontMetrics::elidedText's right elision).
    QString title = m_model->nodes().at(node).title;
    std::shared_ptr<const at::TextLayout> layout = layoutOf(title);
    while (layout->size().width > kLabelMaxWidth && title.size() > 1) {
        title.chop(std::max<qsizetype>(1, title.size() / 8));
        layout = layoutOf(title + u"…"_s);
    }
    m_labelLayouts.insert(node, layout);
    return layout;
}

// The labels (graphframe's rule): a rounded box of the label background under the text, dimmed
// labels in the label colour at 0.4.
void LinkGraphView::paintLabels(at::Window &window, at::App &app, const gf::Frame &f)
{
    const std::vector<gf::PlacedLabel> labels = gf::labelsOf(*m_model, f, m_camera.zoom, m_look.labelZoom, false, [&](int node) {
        const at::Size s = labelLayout(app, node)->size();
        return QSizeF(s.width, s.height); // (placeLabels adds the box's room)
    }, m_look.newLook ? QRectF(QPointF(0, 0), size()) : QRectF()); // (the new look: never cut at the edge)
    for (const gf::PlacedLabel &l : labels) {
        const at::Rect box = at::Rect::fromXYWH(m_bounds.left() + float(l.rect.left()), m_bounds.top() + float(l.rect.top()),
                                                float(l.rect.width()), float(l.rect.height()));
        window.paintQuad(box, at::Background::solid(m_look.labelBackground), {}, {}, at::Corners::all(3));
        at::TextPaintStyle style;
        style.color = l.dimmed ? m_look.label.fadedBy(0.4f) : m_look.label;
        window.paintText(*labelLayout(app, l.node), {box.left() + 3, box.top() + 1}, std::span<const at::TextPaintStyle>(&style, 1));
    }
    m_labels = int(labels.size());
}

// ---- gestures (GraphItem's: graphframe's thresholds and outcomes) ----

void LinkGraphView::press(at::Point p)
{
    m_pressPos = m_lastPos = local(p);
    m_pressNode = m_model ? gf::nodeAt(*m_model, m_camera, size(), m_pressPos, gf::hitSlack(m_look.touch)) : -1;
    m_gesture = Gesture::Pending;
}

void LinkGraphView::move(at::Point p, bool pressed, at::Context<LinkGraphView> &cx)
{
    const QPointF pos = local(p);
    if (!pressed || m_gesture == Gesture::None) {
        if (!m_look.touch && m_model)
            setHovered(gf::nodeAt(*m_model, m_camera, size(), pos, gf::hitSlack(false)));
        cx.notify();
        return;
    }
    if (m_gesture == Gesture::Pending && !startDrag(pos))
        return;
    if (m_gesture == Gesture::DragNode)
        m_model->dragTo(m_pressNode, m_camera.toWorld(pos, size()));
    else
        panBy(pos - m_lastPos);
    m_lastPos = pos;
    cx.notify();
}

// A press moved past the threshold: a node's drag, else the background's pan; false: not yet.
bool LinkGraphView::startDrag(QPointF pos)
{
    if (std::hypot(pos.x() - m_pressPos.x(), pos.y() - m_pressPos.y()) < gf::dragThreshold(m_look.touch))
        return false;
    m_gesture = m_pressNode >= 0 ? Gesture::DragNode : Gesture::Pan;
    if (m_gesture == Gesture::DragNode)
        m_model->beginDrag(m_pressNode);
    userMoved();
    return true;
}

void LinkGraphView::release(at::Context<LinkGraphView> &cx)
{
    if (m_gesture == Gesture::Pending) {
        const QString id = idOf(m_pressNode);
        switch (gf::tapOf(m_pressNode, m_selected, m_look.touch)) {
        case gf::Tap::Open:
            select(m_pressNode);
            act(u"open"_s, {{u"id"_s, id}});
            break;
        case gf::Tap::Select: {
            select(m_pressNode);
            const QPointF at = m_camera.toScreen(m_model->position(m_pressNode).x(), m_model->position(m_pressNode).y(), size());
            act(u"selected"_s, {{u"id"_s, id}, {u"x"_s, at.x()}, {u"y"_s, at.y()}});
            break;
        }
        case gf::Tap::Clear:
            select(-1);
            act(u"background"_s);
            break;
        }
    }
    if (m_gesture == Gesture::DragNode && m_model)
        m_model->endDrag(m_pressNode);
    m_gesture = Gesture::None;
    m_pressNode = -1;
    cx.notify();
}

// The wheel zooms at the pointer; a touchpad's scroll (precise, no Ctrl) pans.
void LinkGraphView::wheel(const at::ScrollWheelEvent &e, at::Context<LinkGraphView> &cx)
{
    if (e.precise && !e.modifiers.control) {
        panBy({-e.delta.x, -e.delta.y});
    } else {
        // (Back to Qt's eighths of a degree: the Qt host's 48 px a notch of 120.)
        const float delta = e.delta.y != 0 ? e.delta.y : e.delta.x;
        zoomBy(gf::wheelFactor(int(std::lround(-delta * 120 / 48))), local(e.position));
    }
    cx.notify();
}

// GraphView.qml's keys: + / − zoom, 0 fits, the arrows pan, Enter opens the selected node, Escape
// clears the selection — each as the command it is.
bool LinkGraphView::keyDown(const at::Keystroke &k, at::Context<LinkGraphView> &cx)
{
    static const struct {
        std::u16string_view key;
        const char16_t *command;
        double a, b;
    } keys[] = {{u"+", u"zoomBy", 1.25, 0}, {u"=", u"zoomBy", 1.25, 0},  {u"-", u"zoomBy", 0.8, 0},
                {u"0", u"fitAll", 0, 0},      {u"left", u"panBy", 60, 0},  {u"right", u"panBy", -60, 0},
                {u"up", u"panBy", 0, 60},     {u"down", u"panBy", 0, -60}};
    if (k.modifiers.any())
        return false;
    for (const auto &entry : keys)
        if (k.key == entry.key) {
            const QString name = QString::fromUtf16(entry.command);
            command(name, name == u"zoomBy" ? QVariantMap{{u"factor"_s, entry.a}} : QVariantMap{{u"dx"_s, entry.a}, {u"dy"_s, entry.b}}, cx);
            return true;
        }
    if (m_selected < 0 || (k.key != u"enter" && k.key != u"escape"))
        return false;
    if (k.key == u"enter") {
        act(u"open"_s, {{u"id"_s, selectedId()}});
    } else {
        select(-1);
        act(u"selected"_s, {{u"id"_s, QString()}});
    }
    cx.notify();
    return true;
}

void LinkGraphView::command(const QString &name, const QVariantMap &args, at::Context<LinkGraphView> &cx)
{
    using Command = void (LinkGraphView::*)(const QVariantMap &);
    static const std::pair<QStringView, Command> commands[] = {{u"zoomBy", &LinkGraphView::zoomCommand},
                                                               {u"panBy", &LinkGraphView::panCommand},
                                                               {u"centerOn", &LinkGraphView::centerOn},
                                                               {u"fitAll", &LinkGraphView::fitAll},
                                                               {u"resetView", &LinkGraphView::resetView},
                                                               {u"select", &LinkGraphView::selectCommand}};
    for (const auto &[n, c] : commands)
        if (name == n)
            (this->*c)(args);
    cx.notify();
}

// {factor, x?, y?}: zoomed at (x, y), the view's centre without them.
void LinkGraphView::zoomCommand(const QVariantMap &args)
{
    const double x = args.value(u"x"_s, -1).toDouble();
    const double y = args.value(u"y"_s, -1).toDouble();
    zoomBy(args.value(u"factor"_s, 1).toDouble(), x < 0 || y < 0 ? QPointF(size().width() / 2, size().height() / 2) : QPointF(x, y));
}

void LinkGraphView::panCommand(const QVariantMap &args)
{
    panBy({args.value(u"dx"_s).toDouble(), args.value(u"dy"_s).toDouble()});
}

// {id, zoom?}: the node at the view's centre, at `zoom` (else a little past the labels' zoom).
void LinkGraphView::centerOn(const QVariantMap &args)
{
    const int i = m_model ? m_model->indexOf(args.value(u"id"_s).toString()) : -1;
    if (i < 0)
        return;
    const QPointF p = m_model->position(i);
    const double zoom = args.value(u"zoom"_s, -1).toDouble();
    m_camera = {p.x(), p.y(), zoom > 0 ? zoom : std::max(m_camera.zoom, double(m_look.labelZoom) * 1.15)};
    m_autoFit = false;
}

void LinkGraphView::fitAll(const QVariantMap &)
{
    if (m_model && m_model->nodeCount() > 0)
        m_camera = gf::fitCamera(m_model->bounds(), size(), fit());
}

// Fitting the graph again, and while its layout unfolds (until the user moves the camera).
void LinkGraphView::resetView(const QVariantMap &)
{
    m_autoFit = true;
}

void LinkGraphView::selectCommand(const QVariantMap &args)
{
    select(m_model ? m_model->indexOf(args.value(u"id"_s).toString()) : -1);
}

void LinkGraphView::revealRow(int row, at::Context<LinkGraphView> &cx)
{
    command(u"centerOn"_s, {{u"id"_s, idOf(row)}}, cx);
    select(row);
}

void LinkGraphView::setHovered(int node)
{
    if (node == m_hovered)
        return;
    m_hovered = node;
    QVariantMap args{{u"id"_s, idOf(node)}};
    if (node >= 0) {
        const QPointF at = m_camera.toScreen(m_model->position(node).x(), m_model->position(node).y(), size());
        args.insert(u"x"_s, at.x());
        args.insert(u"y"_s, at.y());
    }
    act(u"hovered"_s, args);
}

void LinkGraphView::select(int node)
{
    m_selected = node;
}

void LinkGraphView::zoomBy(double factor, QPointF at)
{
    if (factor <= 0)
        return;
    m_camera = gf::zoomedAt(m_camera, m_camera.zoom * factor, m_camera.toWorld(at, size()), at, size(), fit());
    userMoved();
}

void LinkGraphView::panBy(QPointF delta)
{
    m_camera.cx -= delta.x() / m_camera.zoom;
    m_camera.cy -= delta.y() / m_camera.zoom;
    userMoved();
}

void LinkGraphView::userMoved()
{
    if (m_autoFit)
        act(u"moved"_s);
    m_autoFit = false;
}

void LinkGraphView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

} // namespace brulion::views::atr
