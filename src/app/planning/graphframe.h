// A frame of the link graph as the user sees it, for every renderer of a GraphModel (GraphItem's
// scene graph and QPainter, the graph drawn by Atrament: docs/ATRAMENT.md "Views of the notebook"):
// the camera, where each node is on screen and whether it shows, the highlighted neighbourhood,
// the node under a point and the labels placed. Pure: no Qt Quick, no painting.
#pragma once

#include "graphmodel.h"

#include <QPointF>
#include <QRectF>
#include <QSizeF>

#include <functional>
#include <vector>

namespace brulion::planning::graphframe {

// The camera: `zoom` screen px per world unit, the world point (cx, cy) at the view's centre.
struct Camera {
    double cx = 0;
    double cy = 0;
    double zoom = 1;
    QPointF toScreen(double x, double y, QSizeF size) const
    {
        return {(x - cx) * zoom + size.width() / 2, (y - cy) * zoom + size.height() / 2};
    }
    QPointF toWorld(QPointF s, QSizeF size) const
    {
        return {(s.x() - size.width() / 2) / zoom + cx, (s.y() - size.height() / 2) / zoom + cy};
    }
};

// The camera that shows `bounds` (the nodes' world box) whole in `size` inside the margins (`top`,
// `bottom`: px kept clear of a toolbar and the zoom buttons; 36 px at the sides), its zoom within
// [minZoom, min(maxZoom, 2.2)].
struct Fit {
    double top = 0;
    double bottom = 0;
    double minZoom = 0.05;
    double maxZoom = 6;
};
Camera fitCamera(QRectF bounds, QSizeF size, const Fit &fit);
// The camera zoomed to `zoom` (clamped to the fit's range) keeping the world point `world` at the
// screen point `screen`.
Camera zoomedAt(const Camera &camera, double zoom, QPointF world, QPointF screen, QSizeF size, const Fit &fit);
// A wheel's `steps` (eighths of a degree, as Qt's angleDelta) as a zoom factor.
double wheelFactor(int steps);

// What a press released where it was (no drag) does: on a node with the mouse, open it (selected);
// with a finger, select it first and open it on a second tap; on the background, clear the
// selection.
enum class Tap { Open, Select, Clear };
Tap tapOf(int pressed, int selected, bool touch);
// How far a press moves before it is a drag (a finger's farther).
inline double dragThreshold(bool touch) { return touch ? 10 : 4; }
// The slack around a disc for hits (a finger's wider).
inline double hitSlack(bool touch) { return touch ? 20 : 5; }

// A node's colour by its kind, among a renderer's four (a page's for any other).
template<class Color>
const Color &kindColor(GraphModel::Kind kind, const Color &page, const Color &journal, const Color &tag, const Color &missing)
{
    switch (kind) {
    case GraphModel::Kind::Journal: return journal;
    case GraphModel::Kind::Tag: return tag;
    case GraphModel::Kind::Missing: return missing;
    case GraphModel::Kind::Page: break;
    }
    return page;
}

// A node's disc radius on screen at `zoom`: never below 1.6 px.
double discRadius(const GraphModel::Node &node, double zoom);
// An edge's width at `zoom`: never thinner than 1 px (the links stay visible zoomed out), at most 2.
double edgeWidthAt(double zoom);

// The highlight among the first `n` nodes: the hovered, else the selected node, with its
// neighbours; the local graph's centre.
struct Highlight {
    int hl = -1;            // −1 none
    std::vector<char> hood; // hl and its neighbours; empty without a highlight (nothing dimmed)
    int focus = -1;         // −1 none
};
Highlight highlightOf(const GraphModel &model, int n, int hovered, int selected);

// Screen positions and visibility of the nodes, the highlight and its neighbourhood.
struct Frame {
    int n = 0;
    std::vector<QPointF> pos;
    std::vector<char> visible;
    int hl = -1;            // the hovered, else the selected node; −1 none
    std::vector<char> hood; // hl and its neighbours; empty without a highlight (nothing dimmed)
    bool dimming = false;
    int focus = -1; // the local graph's centre; −1 none
};
Frame frameOf(const GraphModel &model, const Camera &camera, QSizeF size, int hovered, int selected);

// The node whose disc (and `slack` px around it) holds `pos`, the nearest edge first; −1 none (or
// the layout still settling: nothing drawn).
int nodeAt(const GraphModel &model, const Camera &camera, QSizeF size, QPointF pos, double slack);

struct PlacedLabel {
    int node = -1;
    QRectF rect;
    bool dimmed = false;
};
inline constexpr int MaxLabels = 260;
// The labels of a frame: at `labelZoom` and closer every visible node, else the highlighted
// neighbourhood, the local centre and the best connected nodes (more of them as the camera comes
// closer), never overlapping (except the highlighted one), at most MaxLabels; `sparse` (a slow
// moving frame): the highlighted and the focused node only. `textSize(node)`: its label's size.
/// `inside` (not empty: the new look's view rect): labels moved inside it (geometry::placeLabels).
std::vector<PlacedLabel> labelsOf(const GraphModel &model, const Frame &frame, double zoom, double labelZoom, bool sparse,
                                  const std::function<QSizeF(int node)> &textSize, const QRectF &inside = {});

} // namespace brulion::planning::graphframe
