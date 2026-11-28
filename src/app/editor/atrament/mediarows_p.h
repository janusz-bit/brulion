// PageView's media rows' private parts (mediarows.cpp, queryrows.cpp): the frames' state — the
// pictures held, the embedded blocks read from their HTML, the query models — and the few icons
// Atrament draws itself until it has BIcon's.
#pragma once

#include "editorhost.h"
#include "pageview.h"
#include "picturecache.h"
#include "queryresultmodel.h"
#include "viewresultmodel.h"

#include "markdown/renderedtext.h"
#include "scene/vectorpath.h"

#include <QCoreApplication>
#include <QHash>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <numbers>
#include <optional>
#include <memory>
#include <unordered_map>
#include <utility>
#include <vector>

namespace brulion::editor::atr {

namespace at = brulion::atrament;

// A string of a QML view's translation context (its Polish words, one translation for both).
inline QString translated(const char *context, const char *text, int n = -1)
{
    return QCoreApplication::translate(context, text, nullptr, n);
}

// A PDF's tile (PdfEmbedTile): its page's shape (height over width: the page's size, else its
// thumbnail's, else A4's; between 1/32 and 32), its width (297 px upright, 480 wide, at most 420
// high) and the caption after the file's name ("· 12 pages · p. 3").
double pdfAspect(const QVariantMap &e);
float pdfWidth(double aspect);
QString pdfDetails(int pages, int page);

// An icon of Atrament's own until it draws BIcon's: a page (with lines for "file-text"), a
// picture (a frame with a hill), a link (two rings) — outlines in `color`, centred in `b`.
enum class Glyph { File, FileText, Picture, Heading, Link, Filter, Info };

inline void paintGlyph(at::Window &w, at::Rect b, at::Color color, Glyph glyph)
{
    const float cx = b.left() + b.width() / 2;
    const float cy = b.top() + b.height() / 2;
    const float s = std::min(b.width(), b.height());
    const float stroke = std::max(1.2f, s / 10);
    switch (glyph) {
    case Glyph::File:
    case Glyph::FileText: {
        const at::Rect page = at::Rect::fromXYWH(cx - s * 0.34f, cy - s * 0.44f, s * 0.68f, s * 0.88f);
        w.paintQuad(page, std::nullopt, at::Edges::all(stroke), color, at::Corners::all(s * 0.12f));
        if (glyph == Glyph::FileText)
            for (int i = 0; i < 2; ++i)
                w.paintQuad(at::Rect::fromXYWH(page.left() + s * 0.16f, page.top() + s * (0.34f + 0.2f * float(i)),
                                               page.width() - s * 0.32f, stroke),
                            at::Background::solid(color), {}, {}, {});
        break;
    }
    case Glyph::Picture: {
        const at::Rect frame = at::Rect::fromXYWH(cx - s * 0.44f, cy - s * 0.36f, s * 0.88f, s * 0.72f);
        w.paintQuad(frame, std::nullopt, at::Edges::all(stroke), color, at::Corners::all(s * 0.12f));
        w.paintPath(color, [&](at::Window::PathPainter &p) {
            p.moveTo({frame.left() + stroke, frame.bottom() - stroke});
            p.lineTo({frame.left() + frame.width() * 0.38f, frame.top() + frame.height() * 0.45f});
            p.lineTo({frame.left() + frame.width() * 0.62f, frame.bottom() - frame.height() * 0.3f});
            p.lineTo({frame.left() + frame.width() * 0.75f, frame.top() + frame.height() * 0.55f});
            p.lineTo({frame.right() - stroke, frame.bottom() - stroke});
            p.close();
        });
        break;
    }
    case Glyph::Heading:
        for (const float x : {cx - s * 0.3f, cx + s * 0.3f - stroke})
            w.paintQuad(at::Rect::fromXYWH(x, cy - s * 0.38f, stroke, s * 0.76f), at::Background::solid(color), {}, {}, {});
        w.paintQuad(at::Rect::fromXYWH(cx - s * 0.3f, cy - stroke / 2, s * 0.6f, stroke), at::Background::solid(color), {},
                    {}, {});
        break;
    case Glyph::Filter:
        // A funnel.
        w.paintPath(color, [&](at::Window::PathPainter &p) {
            p.moveTo({cx - s * 0.42f, cy - s * 0.36f});
            p.lineTo({cx + s * 0.42f, cy - s * 0.36f});
            p.lineTo({cx + s * 0.08f, cy + s * 0.04f});
            p.lineTo({cx + s * 0.08f, cy + s * 0.4f});
            p.lineTo({cx - s * 0.08f, cy + s * 0.3f});
            p.lineTo({cx - s * 0.08f, cy + s * 0.04f});
            p.close();
        });
        break;
    case Glyph::Info: {
        // A ring with a dot and a bar.
        const float r = s * 0.42f;
        w.paintQuad(at::Rect::fromXYWH(cx - r, cy - r, 2 * r, 2 * r), std::nullopt, at::Edges::all(stroke), color,
                    at::Corners::all(r));
        w.paintQuad(at::Rect::fromXYWH(cx - stroke / 2, cy - r * 0.1f, stroke, r * 0.6f), at::Background::solid(color), {},
                    {}, {});
        w.paintQuad(at::Rect::fromXYWH(cx - stroke / 2, cy - r * 0.5f, stroke, stroke), at::Background::solid(color), {},
                    {}, {});
        break;
    }
    case Glyph::Link: {
        const float r = s * 0.24f;
        for (const float dx : {-r * 0.7f, r * 0.7f})
            w.paintQuad(at::Rect::fromXYWH(cx + dx - r, cy - r * 0.75f, 2 * r, 1.5f * r), std::nullopt, at::Edges::all(stroke),
                        color, at::Corners::all(r * 0.75f));
        break;
    }
    }
}

// BSpinner: a faint ring and an arc of 100° on it turning once in 850 ms, `size` across, centred
// at `c`, as it stands at `now`.
inline void paintSpinner(at::Window &w, at::Point c, float size, at::Color color, std::chrono::steady_clock::time_point now)
{
    const float stroke = std::max(1.5f, size / 9);
    const float r = (size - stroke) / 2;
    at::StrokeStyle line;
    line.width = stroke;
    at::VectorPath ring;
    ring.addEllipse(c, r, r);
    w.strokePath(ring, {}, line, color.fadedBy(0.22f));
    const auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(now.time_since_epoch()).count() % 850;
    const double from = -std::numbers::pi / 2 + double(ms) / 850.0 * 2 * std::numbers::pi;
    const double to = from + 100.0 / 180.0 * std::numbers::pi;
    at::VectorPath arc;
    arc.moveTo({c.x + r * float(std::cos(from)), c.y + r * float(std::sin(from))});
    arc.arcTo(r, r, 0, false, true, {c.x + r * float(std::cos(to)), c.y + r * float(std::sin(to))});
    line.cap = at::LineCap::Round;
    w.strokePath(arc, {}, line, color);
}

inline at::AnyElement glyphElement(float size, at::Color color, Glyph glyph)
{
    return at::canvas([color, glyph](at::Rect b, at::Window &w, at::App &) { paintGlyph(w, b, color, glyph); })
            .size(size)
            .flexShrink0();
}

struct PageView::Media {
    std::shared_ptr<PictureCache> cache;
    int listener = 0;
    // The page's entity (a query's new results draw it again).
    at::App *app = nullptr;
    at::EntityId self = 0;
    // The pictures the last two frames drew: the cache evicts nothing held.
    std::vector<std::shared_ptr<const at::ImageData>> held;
    std::vector<std::shared_ptr<const at::ImageData>> heldBefore;
    std::vector<std::shared_ptr<const PictureCache::Animation>> heldAnimations;
    std::vector<std::shared_ptr<const PictureCache::Animation>> heldAnimationsBefore;
    // Where each animated picture is, by its cache key: the frame shown, when the next is due, the
    // page's frame it was last drawn in and when a frame of the page last replaced that one (it
    // went off screen then, or not: off screen it waits with the time it had left).
    struct Playback {
        int frame = 0;
        std::chrono::steady_clock::time_point due;
        std::chrono::steady_clock::time_point hiddenAt;
        std::uint64_t drawn = 0;
        std::size_t frames = 0;
    };
    QHash<QString, Playback> playback;
    // The frame of animation `a` to draw now in page frame `pageFrame` (a frame not drawn in the
    // last one was off screen: it goes on from where it waited); asks for the next frame's time.
    int animationFrame(const QString &key, const PictureCache::Animation &a, std::uint64_t pageFrame,
                       std::chrono::steady_clock::time_point now);
    // The page drawn again at `due` (an animation's next frame, a spinner's turn): one timer on
    // Atrament's clock, the earliest asked for; nothing asks while nothing of it is drawn.
    at::Subscription wake;
    std::optional<std::chrono::steady_clock::time_point> wakeAt;
    void wakeUp(std::chrono::steady_clock::time_point due, std::chrono::steady_clock::time_point now);
    std::chrono::steady_clock::time_point now() const;
    float scale = 1; // the window's, as the last frame painted
    // Embedded blocks read from their HTML, by the block's uid (read again when the list changes).
    struct Entry {
        enum class Kind { Text, Code, Rule, Nested } kind = Kind::Text;
        std::shared_ptr<const markdown::RenderedText> text;
        QString plain; // a code block's text
        int depth = 0;
        int level = 0;
        int line = -1;
        bool found = false;
        QString view, task, path, raw, title, href, message;
    };
    struct Frame {
        QString kind, title, href, message;
        bool found = false;
        int more = 0;
        std::vector<Entry> entries;
    };
    struct Parsed {
        QVariantList source;
        bool drawable = false;
        std::vector<Frame> frames;
        bool parsed = false;
        std::uint64_t frame = 0; // last drawn
    };
    std::unordered_map<quint64, Parsed> transclusions;
    // Query blocks' results by uid, kept while drawn (queryrows.cpp).
    struct Query {
        std::unique_ptr<QueryResultModel> model;
        std::vector<QMetaObject::Connection> connections;
        std::uint64_t frame = 0;
        QString language;
        // The items' rendered text by row, read from their HTML once.
        std::vector<std::pair<QString, std::shared_ptr<const markdown::RenderedText>>> texts;
        std::vector<std::vector<std::pair<QString, std::shared_ptr<const markdown::RenderedText>>>> cells;
    };
    std::unordered_map<quint64, Query> queries;
    // Database views' rows by uid, kept while drawn (databaserows.cpp): the block's ViewResultModel
    // and its cells' rendered text by row.
    struct View {
        std::unique_ptr<ViewResultModel> model;
        std::vector<QMetaObject::Connection> connections;
        std::uint64_t frame = 0;
        std::vector<std::vector<std::pair<QString, std::shared_ptr<const markdown::RenderedText>>>> cells;
        bool qml = false; // handed to the QML view (a click on it), until it leaves the view
        // A table's rows as the last frame that drew it drew them (window px), its columns.
        std::vector<std::optional<atrament::Rect>> lines;
        // A board's cards (by the view's row) and columns, a calendar's pills and days, the frame
        // (databasedrag.cpp: where a card is dropped, its ghost).
        std::vector<std::optional<atrament::Rect>> cards, groups, days;
        std::optional<atrament::Rect> frameBounds;
        atrament::ScrollHandle boardScroll; // a board's sideways scroll (a dragged card's edges)
        float columnWidth = 0;
        int columns = 0;
        std::optional<atrament::Rect> cellBounds(int viewRow, int column) const
        {
            if (viewRow < 0 || column < 0 || column >= columns || std::size_t(viewRow) >= lines.size() || !lines[std::size_t(viewRow)])
                return std::nullopt;
            const atrament::Rect line = *lines[std::size_t(viewRow)];
            return atrament::Rect::fromXYWH(line.left() + float(column) * columnWidth, line.top(), columnWidth, line.height());
        }
    };
    mutable std::unordered_map<quint64, View> views;

    ~Media()
    {
        if (cache)
            cache->unsubscribe(listener);
        for (auto &[uid, q] : queries)
            for (const QMetaObject::Connection &c : q.connections)
                QObject::disconnect(c);
        for (auto &[uid, v] : views)
            for (const QMetaObject::Connection &c : v.connections)
                QObject::disconnect(c);
    }

    const Parsed &parse(quint64 uid, const QVariantList &list);
};


// A text's runs read from its HTML once (a query's item, a view's cell; kept while the HTML stays).
inline std::shared_ptr<const markdown::RenderedText>
renderedOnce(std::vector<std::pair<QString, std::shared_ptr<const markdown::RenderedText>>> &cache, std::size_t i,
             const QString &html)
{
    if (cache.size() <= i)
        cache.resize(i + 1);
    auto &[source, text] = cache[i];
    if (!text || source != html) {
        source = html;
        text = std::make_shared<markdown::RenderedText>(markdown::renderedTextFromHtml(html));
    }
    return text;
}

// The models of rows not drawn for three frames released (queries', database views'), each out of
// its signals first and deleted later (not inside a signal of its own: the frame runs from
// Atrament's loop).
// The model kept for block `uid` in `models` (Media's queries and views); null: none.
template<class Map>
auto modelOf(const Map &models, quint64 uid) -> decltype(models.begin()->second.model.get())
{
    const auto it = models.find(uid);
    return it != models.end() ? it->second.model.get() : nullptr;
}

// The model of block `uid` kept this frame, drawn or not (uid 0: none).
template<class Map>
void keepModel(Map &models, quint64 uid, std::uint64_t frame)
{
    if (const auto it = models.find(uid); it != models.end())
        it->second.frame = frame;
}

// A tracker recording where the frame drew it as entry `i` of `bounds` (a card, a column, a day).
inline atrament::AnyElement boundsTracker(std::vector<std::optional<atrament::Rect>> *bounds, int i)
{
    return atrament::canvas({})
            .onPrepaint([bounds, i](atrament::Rect b, atrament::Window &, atrament::App &) {
                if (bounds->size() <= std::size_t(i))
                    bounds->resize(std::size_t(i) + 1);
                (*bounds)[std::size_t(i)] = b;
            })
            .absolute()
            .inset(0);
}

template<class Map>
void pruneModels(Map &models, std::uint64_t frame)
{
    for (auto it = models.begin(); it != models.end();) {
        if (it->second.frame + 3 >= frame) {
            ++it;
            continue;
        }
        for (const QMetaObject::Connection &c : it->second.connections)
            QObject::disconnect(c);
        it->second.model.release()->deleteLater();
        it = models.erase(it);
    }
}

} // namespace brulion::editor::atr
