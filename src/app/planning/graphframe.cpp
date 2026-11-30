#include "graphframe.h"

#include "graphgeometry.h"

#include <algorithm>
#include <cmath>

namespace brulion::planning::graphframe {

Camera fitCamera(QRectF b, QSizeF size, const Fit &fit)
{
    constexpr double kMargin = 36;
    constexpr double kMaxFitZoom = 2.2;
    // Labels hang below the nodes: a little extra room at the bottom.
    const double availW = std::max(40.0, size.width() - 2 * kMargin);
    const double availH = std::max(40.0, size.height() - fit.top - fit.bottom - 14);
    const double z = std::min(availW / std::max(1.0, b.width()), availH / std::max(1.0, b.height()));
    // clamp(z, minZoom, min(maxZoom, 2.2)), also defined for a minZoom above 2.2.
    const double zoom = std::max(fit.minZoom, std::min({z, fit.maxZoom, kMaxFitZoom}));
    // The free area's centre is (top - bottom) / 2 px below the view's centre.
    return {b.center().x(), b.center().y() - (fit.top - fit.bottom - 14) / 2 / zoom, zoom};
}

Camera zoomedAt(const Camera &camera, double zoom, QPointF world, QPointF screen, QSizeF size, const Fit &fit)
{
    Camera c = camera;
    c.zoom = std::clamp(zoom, fit.minZoom, fit.maxZoom);
    c.cx = world.x() - (screen.x() - size.width() / 2) / c.zoom;
    c.cy = world.y() - (screen.y() - size.height() / 2) / c.zoom;
    return c;
}

double wheelFactor(int steps)
{
    return std::pow(1.0018, double(steps));
}

Tap tapOf(int pressed, int selected, bool touch)
{
    if (pressed < 0)
        return Tap::Clear;
    return touch && pressed != selected ? Tap::Select : Tap::Open;
}

double discRadius(const GraphModel::Node &node, double zoom)
{
    return std::max(1.6, node.radius * zoom);
}

double edgeWidthAt(double zoom)
{
    return std::clamp(zoom * 1.1, 1.0, 2.0);
}

Highlight highlightOf(const GraphModel &model, int n, int hovered, int selected)
{
    Highlight h;
    if (const int hl = hovered >= 0 ? hovered : selected; hl >= 0 && hl < n) {
        h.hl = hl;
        h.hood.assign(size_t(n), 0);
        h.hood[size_t(hl)] = 1;
        for (const int j : model.adjacency().at(hl))
            if (j < n)
                h.hood[size_t(j)] = 1;
    }
    const int focus = model.focusPath().isEmpty() ? -1 : model.indexOf(model.focusPath());
    h.focus = focus < n ? focus : -1;
    return h;
}

Frame frameOf(const GraphModel &model, const Camera &camera, QSizeF size, int hovered, int selected)
{
    Frame f;
    const auto &nodes = model.nodes();
    const auto &xs = model.xs();
    const auto &ys = model.ys();
    f.n = int(std::min({size_t(nodes.size()), xs.size(), ys.size()}));
    const double w = size.width();
    const double h = size.height();
    f.pos.resize(size_t(f.n));
    f.visible.assign(size_t(f.n), 0);
    const double margin = 40;
    for (int i = 0; i < f.n; ++i) {
        const QPointF p = camera.toScreen(xs[size_t(i)], ys[size_t(i)], size);
        f.pos[size_t(i)] = p;
        if (!std::isfinite(p.x()) || !std::isfinite(p.y()))
            continue;
        const double r = discRadius(nodes.at(i), camera.zoom);
        f.visible[size_t(i)] =
                p.x() + r >= -margin && p.x() - r <= w + margin && p.y() + r >= -margin && p.y() - r <= h + margin;
    }
    Highlight lit = highlightOf(model, f.n, hovered, selected);
    f.hl = lit.hl;
    f.hood = std::move(lit.hood);
    f.dimming = !f.hood.empty();
    f.focus = lit.focus;
    return f;
}

int nodeAt(const GraphModel &model, const Camera &camera, QSizeF size, QPointF pos, double slack)
{
    if (model.settling()) // (nothing is drawn yet)
        return -1;
    const auto &nodes = model.nodes();
    const auto &xs = model.xs();
    const auto &ys = model.ys();
    int best = -1;
    double bestD = 0;
    const int n = int(std::min({size_t(nodes.size()), xs.size(), ys.size()}));
    for (int i = 0; i < n; ++i) {
        const QPointF s = camera.toScreen(xs[size_t(i)], ys[size_t(i)], size);
        const double r = discRadius(nodes.at(i), camera.zoom);
        const double dist = std::hypot(s.x() - pos.x(), s.y() - pos.y()); // (NaN for a node not placed)
        if (dist <= r + slack && (best < 0 || dist - r < bestD)) {
            best = i;
            bestD = dist - r;
        }
    }
    return best;
}

namespace {

// The best connected visible nodes: a few when far away, more when closer; none past a fifth of
// the labels' zoom.
std::vector<int> hubs(const GraphModel &model, const Frame &f, double z, double labelZoom)
{
    const auto &nodes = model.nodes();
    std::vector<int> byDegree;
    if (z < labelZoom * 0.2)
        return byDegree;
    for (int i = 0; i < f.n; ++i)
        if (f.visible[size_t(i)] && nodes.at(i).degree > 0)
            byDegree.push_back(i);
    const size_t top = std::min<size_t>(byDegree.size(), z >= labelZoom * 0.7 ? 40 : z >= labelZoom * 0.45 ? 14 : 8);
    std::partial_sort(byDegree.begin(), byDegree.begin() + qsizetype(top), byDegree.end(),
                      [&](int a, int b) { return nodes.at(a).degree > nodes.at(b).degree; });
    byDegree.resize(top);
    return byDegree;
}

// The nodes of `wanted` (a predicate over the node) that are visible.
template<class Wanted>
std::vector<int> visibleWhere(const Frame &f, Wanted wanted)
{
    std::vector<int> out;
    for (int i = 0; i < f.n; ++i)
        if (f.visible[size_t(i)] && wanted(i))
            out.push_back(i);
    return out;
}

// The nodes whose labels may show, unordered: see labelsOf.
std::vector<int> labelCandidates(const GraphModel &model, const Frame &f, double z, double labelZoom, bool sparse)
{
    if (sparse)
        return visibleWhere(f, [&f](int i) { return i == f.hl || i == f.focus; });
    if (z >= labelZoom)
        return visibleWhere(f, [](int) { return true; });
    std::vector<int> candidates = visibleWhere(f, [&f](int i) { return f.dimming && f.hood[size_t(i)]; });
    if (f.focus >= 0 && f.visible[size_t(f.focus)])
        candidates.push_back(f.focus);
    const std::vector<int> best = hubs(model, f, z, labelZoom);
    candidates.insert(candidates.end(), best.begin(), best.end());
    return candidates;
}

// The candidates in the labels' order: the highlighted node, the local centre, the highlighted
// neighbourhood, then by links; each once.
void orderCandidates(const GraphModel &model, const Frame &f, std::vector<int> &candidates)
{
    const auto &nodes = model.nodes();
    const auto priority = [&f](int i) {
        if (i == f.hl)
            return 0;
        if (i == f.focus)
            return 1;
        return f.dimming && f.hood[size_t(i)] ? 2 : 3;
    };
    std::ranges::stable_sort(candidates, [&](int a, int b) {
        const int pa = priority(a), pb = priority(b);
        return pa != pb ? pa < pb : nodes.at(a).degree > nodes.at(b).degree;
    });
    candidates.erase(std::ranges::unique(candidates).begin(), candidates.end());
}

} // namespace

std::vector<PlacedLabel> labelsOf(const GraphModel &model, const Frame &f, double zoom, double labelZoom, bool sparse,
                                  const std::function<QSizeF(int node)> &textSize, const QRectF &inside)
{
    std::vector<PlacedLabel> out;
    if (f.n == 0 || model.settling())
        return out;
    const auto &nodes = model.nodes();
    std::vector<int> candidates = labelCandidates(model, f, zoom, labelZoom, sparse);
    orderCandidates(model, f, candidates);
    std::vector<geometry::LabelCandidate> ordered;
    ordered.reserve(candidates.size());
    for (const int i : candidates)
        ordered.push_back({.node = i,
                           .centre = f.pos[size_t(i)],
                           .radius = discRadius(nodes.at(i), zoom),
                           .text = textSize(i),
                           .always = i == f.hl});
    const QList<QRectF> rects = geometry::placeLabels(ordered, MaxLabels, inside);
    for (size_t k = 0; k < ordered.size(); ++k) {
        const QRectF &rect = rects.at(qsizetype(k));
        if (!rect.isNull())
            out.push_back({ordered[k].node, rect, f.dimming && !f.hood[size_t(ordered[k].node)]});
    }
    return out;
}

} // namespace brulion::planning::graphframe
