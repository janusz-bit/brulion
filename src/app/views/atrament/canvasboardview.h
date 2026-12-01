// CanvasBoardView — a canvas's groups and edges drawn by Atrament (docs/ATRAMENT.md "Views of the
// notebook", Canvas): CanvasView.qml's world under its cards — each group's frame (its tint at 0.08
// or the sunken background at 0.55, its border: the tint, else the strong border; the accent and
// thicker while selected) and each edge (the selection's ring, the curve, its arrowheads; the
// edge's colour, else the faint line; the accent while selected), in canvas units on the board's
// camera (CanvasEditor: zoom, panX, panY), over the cards and edges in view (its CanvasNodeModel
// and CanvasEdgeModel, in z-order). Drawing only: the board keeps every gesture, the cards (a
// group's label and its background picture too), the edges' labels and an edge being dragged out
// stay QML. AtramentView's kind "canvasboard" over the CanvasEditor.
#pragma once

#include "lookmap.h"
#include "ui/atrament.h"

#include <QMetaObject>
#include <QPointer>
#include <QRectF>
#include <QString>
#include <QVariantMap>

#include <functional>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

namespace brulion::canvasview {
class CanvasCards;
class CanvasEditor;
}
namespace brulion::editor::atr {
class PictureCache;
}

namespace brulion::views::atr {

// The board's rules as CanvasEdge.qml and CanvasCard.qml draw them. Pure (the view's and the tests').
namespace canvasboard {
// An edge's width in canvas units at `zoom`: 2.5, wider when zoomed out (1.2 screen px at least).
double edgeWidth(double zoom);
// A group frame's border in canvas units at `zoom`: 1.5 screen px, 2.5 selected.
double groupBorder(double zoom, bool selected);
// A Rectangle's frame as Qt Quick draws it without antialiasing: its outer edges on whole device
// pixels (at `scale` device px per px), each side's border from that edge to its inner edge, also
// rounded (`border` px wide: 1.5 is 1 or 2 by where the side falls), at least a device pixel.
struct Frame {
    QRectF outer;
    double top = 0, right = 0, bottom = 0, left = 0;
};
Frame snappedFrame(QRectF outer, double border, double scale);
} // namespace canvasboard

struct CanvasBoardLook {
    atrament::Color accent = atrament::rgb(0x3b5bdb);           // Theme.accent
    atrament::Color line = atrament::rgb(0x8c959f);             // Theme.fgFaint (an edge's)
    atrament::Color strongBorder = atrament::rgba(0x1f23283d);  // Theme.borderStrong (a group's)
    atrament::Color sunken = atrament::rgb(0xf3f1ec);           // Theme.bgSunken
    float radius = 14;                                          // Theme.radiusLg
    bool dark = false;                                          // Theme.dark (the presets' shades)
    // The new look (Theme.newLook; DESIGN.md "Nocny 2"): at night a group without a colour on Layer 2
    // (the sunken background opaque) with no line around it ("The No Hairline Rule": it parts from
    // the board's Ground by its shade), the accent's border while selected; by day as before.
    bool newLook = false;
    QPointer<canvasview::CanvasCards> cards; // a group's background picture's URL (its pictureUrl)

    static CanvasBoardLook fromMap(const QVariantMap &look);
};

class CanvasBoardView {
public:
    using Look = CanvasBoardLook;
    enum class Part { Group, Edge };
    static Part partNamed(const QString &name) { return name == u"edge" ? Part::Edge : Part::Group; }

    CanvasBoardView(atrament::Context<CanvasBoardView> &cx, canvasview::CanvasEditor *board);
    ~CanvasBoardView();
    CanvasBoardView(const CanvasBoardView &) = delete;
    CanvasBoardView &operator=(const CanvasBoardView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<CanvasBoardView> &cx);
    void setLook(CanvasBoardLook look, atrament::Context<CanvasBoardView> &cx);
    const CanvasBoardLook &look() const { return m_look; }

    std::function<void(const QString &action, const QVariantMap &args)> onAction;

    // Where a group (its row among the board's cards) or an edge (its row) was drawn in the last
    // frame (window px; an edge: its curve's box).
    std::optional<atrament::Rect> partBounds(int row, Part part) const;
    int groupsDrawn() const { return int(m_groups.size()); }
    int edgesDrawn() const { return int(m_edges.size()); }
    int currentRow() const { return -1; }
    void revealRow(int, atrament::Context<CanvasBoardView> &) { }

private:
    struct Drawn {
        int row = -1;
        atrament::Rect bounds;
    };
    void paint(atrament::Rect bounds, atrament::Window &window);
    void paintGroups(atrament::Window &window, const atrament::PathTransform &t);
    void paintEdges(atrament::Window &window, const atrament::PathTransform &t);
    atrament::Color tinted(const QString &canvasColor, atrament::Color fallback) const;
    std::pair<atrament::Color, atrament::Color> groupColours(atrament::Color tint, bool selected) const;
    void paintBackground(atrament::Window &window, atrament::Rect frame, const QString &path, const QString &style);

    QPointer<canvasview::CanvasEditor> m_board;
    std::vector<QMetaObject::Connection> m_connections;
    CanvasBoardLook m_look;
    std::vector<Drawn> m_groups, m_edges;
    std::shared_ptr<editor::atr::PictureCache> m_pictures;
    int m_subscription = 0;
};

} // namespace brulion::views::atr
