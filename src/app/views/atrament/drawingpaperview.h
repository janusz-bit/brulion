// DrawingPaperView — the drawing editor's paper and committed elements drawn by Atrament
// (docs/ATRAMENT.md "Views of the notebook", Drawings): what DrawingCanvas's cached view showed —
// the paper's colour, its lines or grid (one device pixel, at the scene's multiples of their
// spacing, none closer than 6 px), and every element in view but those being worked on (a moved
// selection, erased ones, a text being edited) — on the canvas's camera (DrawingCanvas::layer()).
// Freehand lines, shapes, lines and arrows as Atrament's paths (their areas, ink, outlines with
// round caps and joins and their dashes, hatching, arrowheads; an element's opacity in its colours);
// text and pictures as DrawingCanvas painted them (drawingrender.h paintElement into a picture of
// their box at the zoom: the same fonts, rotation, flips, the backdrop's dark twin). Drawing only:
// the DrawingCanvas over it (`layerElsewhere`) keeps the input and draws what is being made on
// top. AtramentView's kind "drawingpaper" over the DrawingCanvas.
#pragma once

#include "ui/atrament.h"

#include <QHash>
#include <QMetaObject>
#include <QPainterPath>
#include <QPointer>
#include <QRectF>
#include <QSet>
#include <QString>
#include <QVariantMap>

#include <functional>
#include <memory>
#include <optional>
#include <vector>

namespace brulion::drawingview {
class DrawingCanvas;
struct Prepared;
}
namespace brulion::drawing {
struct Stroke;
}

namespace brulion::views::atr {

// A QPainterPath as Atrament's path (moves, lines, cubic curves, closes). Pure.
atrament::VectorPath vectorPathOf(const QPainterPath &path);
// The scene's multiples of `spacing` in [from, to] (none for a span of over 10 000 of them).
std::vector<double> ruleOffsets(double from, double to, double spacing);
// `exact` grown to whole device pixels at `dpr`.
QRectF pixelBox(QRectF exact, double dpr);

// The new look (Theme.newLook; DESIGN.md "Nocny 2": the note on Ground): the drawing's default
// paper (white, or see-through) shown in the app's own light or dark takes the page's ground —
// true black at night, cool paper by day — and its lines and grid the rule of that ground; a paper
// of the drawing's own colour, a drawing shown in the other theme than the app's and the ink as
// they are. Off, the paper as DrawingCanvas paints it.
struct DrawingPaperLook {
    bool newLook = false;
    bool dark = false;                                // the app's theme (Theme.dark)
    atrament::Color ground = atrament::rgb(0xffffff); // Theme.bg

    static DrawingPaperLook fromMap(const QVariantMap &look);
};

// The paper's and its rules' colours as shown ("#rrggbb"): drawing::displayPaper / displayRule of
// `paper` shown `dark`, or the look's ground (above) and its rule. Pure.
struct PaperShown {
    QString paper;
    QString rule;
};
PaperShown paperShown(QStringView paper, bool dark, const DrawingPaperLook &look);

class DrawingPaperView {
public:
    using Look = DrawingPaperLook;
    enum class Part { Element };
    static Part partNamed(const QString &) { return Part::Element; }

    DrawingPaperView(atrament::Context<DrawingPaperView> &cx, drawingview::DrawingCanvas *canvas);
    ~DrawingPaperView();
    DrawingPaperView(const DrawingPaperView &) = delete;
    DrawingPaperView &operator=(const DrawingPaperView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<DrawingPaperView> &cx);
    void setLook(DrawingPaperLook look, atrament::Context<DrawingPaperView> &cx)
    {
        m_look = look;
        cx.notify();
    }
    const DrawingPaperLook &look() const { return m_look; }

    std::function<void(const QString &action, const QVariantMap &args)> onAction;

    // Where element `index` (the drawing's order) was drawn in the last frame (window px; its
    // prepared bounds), none when it was not (out of view, hidden).
    std::optional<atrament::Rect> partBounds(int index, Part) const;
    int elementsDrawn() const { return int(m_drawn.size()); }
    int rulesDrawn() const { return m_rules; }
    int currentRow() const { return -1; }
    void revealRow(int, atrament::Context<DrawingPaperView> &) { }

private:
    struct Paths; // an element's paths as Atrament's, by its key and version
    void paint(atrament::Rect bounds, atrament::Window &window);
    void paintPaper(atrament::Rect bounds, atrament::Window &window);
    void paintRule(atrament::Window &window, atrament::Rect line, atrament::Color color);
    void paintElement(int index, atrament::Rect bounds, atrament::Window &window);
    void paintFill(atrament::Window &window, const drawingview::Prepared &p, const Paths &paths,
                   const atrament::PathTransform &t, atrament::Color fill) const;
    void paintLines(atrament::Window &window, const drawing::Stroke &e, const drawingview::Prepared &p,
                    const Paths &paths, const atrament::PathTransform &t, atrament::Color ink) const;
    void paintRaster(int index, atrament::Rect bounds, atrament::Window &window);
    std::shared_ptr<const atrament::ImageData> rasterOf(int index, QRectF box, float dpr) const;
    void letGo(const QSet<QString> &shown);
    const Paths &pathsOf(int index);

    QPointer<drawingview::DrawingCanvas> m_canvas;
    DrawingPaperLook m_look;
    std::vector<QMetaObject::Connection> m_connections;
    QHash<QString, std::shared_ptr<Paths>> m_paths;
    struct Raster {
        QString key; // element key, version, zoom, theme
        std::shared_ptr<const atrament::ImageData> image;
    };
    QHash<QString, Raster> m_rasters;
    std::vector<std::pair<int, atrament::Rect>> m_drawn;
    int m_rules = 0;
    float m_scale = 1; // the scene → item scale of the last frame
    atrament::Point m_offset;
};

} // namespace brulion::views::atr
