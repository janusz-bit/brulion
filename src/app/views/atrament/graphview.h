// LinkGraphView — the link graph drawn by Atrament (docs/ATRAMENT.md "Views of the notebook",
// Graph): a GraphModel (src/app/planning/graphmodel.h: its nodes, edges and the simulation's
// positions) drawn as GraphItem draws it, through the same rules (planning/graphframe.h): the
// camera fitting the graph while the layout unfolds until the user moves it; the edges (the
// highlighted node's stronger); the discs by kind (a missing page a ring), the others dimmed while
// a node is highlighted; the local centre's and the highlighted node's rings; the labels placed
// without overlapping. Gestures: the mouse over a node highlights it, a click opens it; a finger's
// first tap selects, the second opens; a node dragged moves it (the simulation follows); the
// background dragged pans; the wheel zooms at the pointer (a touchpad's scroll pans); two fingers'
// pinch zooms at their centre.
//
// What it asks of its host (GraphView.qml) goes to `onAction(action, args)`:
//
//   "open"       {id}         a node clicked (a finger: tapped again)
//   "selected"   {id, x, y}   a node tapped by a finger (its card at x, y)
//   "hovered"    {id, x, y}   the mouse came onto a node ("" when it left: id empty)
//   "background"              the background tapped (the selection cleared)
//   "moved"                   the user moved the camera (GraphView: the view no longer fitted)
//
// and what the host asks of it is `command(name, args)`: "zoomBy" {factor, x?, y?}, "panBy" {dx,
// dy}, "centerOn" {id, zoom?}, "fitAll", "resetView" (fitting again while the layout unfolds),
// "select" {id}. Keys while it has the focus: + / − zoom, 0 fits, the arrows pan, Enter opens the
// selected node, Escape clears the selection.
#pragma once

#include "graphframe.h"
#include "graphmodel.h"
#include "ui/atrament.h"

#include <QDate>
#include <QHash>
#include <QMetaObject>
#include <QPointer>
#include <QString>
#include <QVariantMap>

#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <vector>

namespace brulion::views::atr {

// GraphView.qml's GraphItem colours and sizes (Theme).
struct GraphLook {
    atrament::Color background = atrament::rgb(0xffffff);
    atrament::Color edge = atrament::rgba(0x1f23286b);       // Theme.fg at 0.42
    atrament::Color highlight = atrament::rgb(0x3b5bdb);     // Theme.accent
    atrament::Color page = atrament::rgb(0x3b5bdb);          // Theme.link
    atrament::Color journal = atrament::rgb(0xe8590c);       // Theme.markColor("journal")
    atrament::Color tag = atrament::rgb(0x2b8a3e);           // Theme.chipRecurrenceFg
    atrament::Color missing = atrament::rgb(0x7a5ea3);       // Theme.linkMissing
    atrament::Color focus = atrament::rgb(0xe67700);         // Theme.warning
    atrament::Color label = atrament::rgb(0x1f2328);         // Theme.fg
    atrament::Color labelBackground = atrament::rgba(0xffffffcc); // Theme.bg at 0.8
    float textSize = 11;    // Theme.textXs
    float labelZoom = 1.15; // a finger's 1.0
    float fitTop = 0;       // px kept clear of the toolbar
    float fitBottom = 0;    // of the zoom buttons
    bool touch = false;
    // The new look (Theme.newLook; docs/REDESIGN.md "Screens → Graph", DESIGN.md "Nocny 2"): the
    // labels moved inside the view, every dot ringed in Ground (the background), today's daily note
    // in `today`, a highlighted node's pages and its neighbours' in `lit`; off, the fields below
    // are not read.
    bool newLook = false;
    atrament::Color today = atrament::rgb(0xff7a66); // Theme.accent (coral)
    atrament::Color lit = atrament::rgb(0xededf0);   // Theme.fg (ink)
    QDate todayDate;                                 // DatesHelper.today
    std::u16string uiFamily;

    static GraphLook fromMap(const QVariantMap &look);
};

class LinkGraphView {
public:
    using Look = GraphLook;
    enum class Part { Node };
    static Part partNamed(const QString &) { return Part::Node; }

    LinkGraphView(atrament::Context<LinkGraphView> &cx, planning::GraphModel *model);
    ~LinkGraphView();
    LinkGraphView(const LinkGraphView &) = delete;
    LinkGraphView &operator=(const LinkGraphView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<LinkGraphView> &cx);
    void setLook(GraphLook look, atrament::Context<LinkGraphView> &cx);
    const GraphLook &look() const { return m_look; }

    std::function<void(const QString &action, const QVariantMap &args)> onAction;
    void command(const QString &name, const QVariantMap &args, atrament::Context<LinkGraphView> &cx);

    planning::graphframe::Camera camera() const { return m_camera; }
    QString hoveredId() const { return idOf(m_hovered); }
    QString selectedId() const { return idOf(m_selected); }
    // Where node `i` was drawn in the last frame (window px; its disc's box).
    std::optional<atrament::Rect> nodeBounds(int i) const;
    int drawnLabels() const { return m_labels; }

    // AtramentView's views (EntityViews): a node by its index, the selected one current.
    std::optional<atrament::Rect> partBounds(int row, Part) const { return nodeBounds(row); }
    int currentRow() const { return m_selected; }
    void revealRow(int row, atrament::Context<LinkGraphView> &cx);

private:
    enum class Gesture { None, Pending, DragNode, Pan };
    QString idOf(int node) const;
    QSizeF size() const { return QSizeF(m_bounds.width(), m_bounds.height()); }
    planning::graphframe::Fit fit() const;
    void paint(atrament::Rect bounds, atrament::Window &window, atrament::App &app);
    void paintEdges(atrament::Window &window, const planning::graphframe::Frame &f) const;
    void paintDiscs(atrament::Window &window, const planning::graphframe::Frame &f) const;
    void paintDisc(atrament::Window &window, int i, planning::GraphModel::Kind kind, bool dimmed, bool lit) const;
    atrament::Color kindColor(planning::GraphModel::Kind kind) const;
    atrament::Color discColor(int i, planning::GraphModel::Kind kind, bool lit) const;
    bool startDrag(QPointF pos);
    void zoomCommand(const QVariantMap &args);
    void panCommand(const QVariantMap &args);
    void centerOn(const QVariantMap &args);
    void fitAll(const QVariantMap &);
    void resetView(const QVariantMap &);
    void selectCommand(const QVariantMap &args);
    void paintRings(atrament::Window &window, const planning::graphframe::Frame &f) const;
    void paintLabels(atrament::Window &window, atrament::App &app, const planning::graphframe::Frame &f);
    std::shared_ptr<const atrament::TextLayout> labelLayout(atrament::App &app, int node);
    QPointF local(atrament::Point p) const { return {p.x - m_bounds.left(), p.y - m_bounds.top()}; }
    void press(atrament::Point p);
    void move(atrament::Point p, bool pressed, atrament::Context<LinkGraphView> &cx);
    void release(atrament::Context<LinkGraphView> &cx);
    void wheel(const atrament::ScrollWheelEvent &e, atrament::Context<LinkGraphView> &cx);
    bool keyDown(const atrament::Keystroke &k, atrament::Context<LinkGraphView> &cx);
    void setHovered(int node);
    void select(int node);
    void zoomBy(double factor, QPointF at);
    void panBy(QPointF delta);
    void userMoved();
    void act(const QString &action, const QVariantMap &args = {}) const;

    QPointer<planning::GraphModel> m_model;
    std::vector<QMetaObject::Connection> m_connections;
    GraphLook m_look;
    planning::graphframe::Camera m_camera;
    bool m_autoFit = true;
    int m_hovered = -1;
    int m_selected = -1;
    Gesture m_gesture = Gesture::None;
    int m_pressNode = -1;
    QPointF m_pressPos, m_lastPos;
    atrament::Rect m_bounds;            // the view's, last frame
    std::vector<atrament::Rect> m_discs; // each node's disc, last frame (an empty one: not shown)
    int m_labels = 0;
    QHash<int, std::shared_ptr<const atrament::TextLayout>> m_labelLayouts;
    atrament::FocusHandle m_focus;
};

} // namespace brulion::views::atr
