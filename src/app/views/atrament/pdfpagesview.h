// PdfPagesView — the PDF viewer's pages drawn by Atrament (docs/ATRAMENT.md "Views of the notebook",
// PDF): ContentPdfView.qml's pages as its Repeater draws them — white paper framed in the theme's
// subtle border (unframed in the new look at night: PdfPagesLook::frame) on the sunken background, the base picture over it, the detail picture once the
// view settled zoomed in, the search's hits (the current one stronger) and the selected text — for
// the pages near the view (PdfViewModel's PdfVisiblePages), their pictures from PdfPagePictures
// (the provider "pdfview"'s, by the same URLs). AtramentView's kind "pdfpages" over the
// PdfViewModel.
//
// Drawing only: the Flickable over it keeps the input (scrolling, a pinch's preview, the selection,
// links, the menu), the pages' QML delegates stay transparent for their links, their "cannot be
// shown" and screen readers; the host tells where the content is through `command("viewport",
// {x, y, scale, originX, originY})` — the Flickable's contentX / contentY and the pinch preview's
// scale around its origin (content coordinates).
#pragma once

#include "pdfpagepictures.h"
#include "ui/atrament.h"

#include <QHash>
#include <QMetaObject>
#include <QPointer>
#include <QPointF>
#include <QRectF>
#include <QSet>
#include <QSizeF>
#include <QUrl>
#include <QString>
#include <QVariantMap>

#include <functional>
#include <memory>
#include <optional>
#include <vector>

namespace brulion::pdfview {
class PdfViewModel;
}

namespace brulion::views::atr {

// Where the content shows. Pure (the view's and the tests').
namespace pdfgeometry {
// A content point in the view: the preview's scale around its origin, then the scroll.
struct Viewport {
    QPointF scroll;   // the Flickable's contentX / contentY
    double scale = 1; // the pinch preview's
    QPointF origin;   // its origin, content coordinates
    QRectF toView(QRectF content) const;
};
// `r` on whole device pixels at `scale` device px per px: its place and its size each rounded, as Qt
// Quick's scene graph places an item.
QRectF snapped(QRectF r, double scale);
// A part of a page given in fractions of it (a hit, a selection's line) on the page's rect.
QRectF onPage(QRectF fraction, QRectF page);
} // namespace pdfgeometry

struct PdfPagesLook {
    atrament::Color background = atrament::rgb(0xf3f1ec); // Theme.bgSunken
    atrament::Color paper = atrament::rgb(0xffffff);      // a page is white, also in the dark theme
    atrament::Color border = atrament::rgba(0x1f232814);  // Theme.borderSubtle
    atrament::Color hit = atrament::rgb(0x3b5bdb);        // Theme.accent
    atrament::Color selection = atrament::rgba(0x4285f459); // one blue on paper in both themes
    // The page's 1-px frame in `border` (off: the paper to its edge — the new look at night,
    // DESIGN.md "The No Hairline Rule": the white page parts from Layer 2 by its shade).
    bool frame = true;

    static PdfPagesLook fromMap(const QVariantMap &look);
};

class PdfPagesView {
public:
    using Look = PdfPagesLook;
    enum class Part { Page };
    static Part partNamed(const QString &) { return Part::Page; }

    PdfPagesView(atrament::Context<PdfPagesView> &cx, pdfview::PdfViewModel *model);
    ~PdfPagesView();
    PdfPagesView(const PdfPagesView &) = delete;
    PdfPagesView &operator=(const PdfPagesView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<PdfPagesView> &cx);
    void setLook(PdfPagesLook look, atrament::Context<PdfPagesView> &cx);
    const PdfPagesLook &look() const { return m_look; }

    std::function<void(const QString &action, const QVariantMap &args)> onAction;
    void command(const QString &name, const QVariantMap &args, atrament::Context<PdfPagesView> &cx);

    // Where page `page` (1-based) was drawn in the last frame (window px).
    std::optional<atrament::Rect> pageBounds(int page) const;
    // Whether its detail picture was drawn in the last frame.
    bool detailDrawn(int page) const { return m_details.contains(page); }
    // The pictures kept (those of the pages drawn in the last frame).
    int keptPictures() const { return m_pictures.count(); }

    // AtramentView's views (EntityViews): a page by its number.
    std::optional<atrament::Rect> partBounds(int row, Part) const { return pageBounds(row); }
    int currentRow() const { return -1; }
    void revealRow(int, atrament::Context<PdfPagesView> &) { }

private:
    struct Shown {
        QString key; // the QImage's cacheKey it was made of
        std::shared_ptr<const atrament::ImageData> image;
    };
    void paint(atrament::Rect bounds, atrament::Window &window);
    // A row of the visible pages: its page, its place (content coordinates), its base picture's
    // size, its detail picture and the detail's place on it.
    struct Row {
        int page = 0;
        QRectF content;
        QSizeF base;
        QUrl detailUrl;
        QRectF detailBox;
    };
    Row rowAt(int row) const;
    void paintPage(int row, atrament::Rect bounds, atrament::Window &window, QSet<QString> &slots);
    void paintDetail(const Row &r, atrament::Rect bounds, atrament::Window &window, QSet<QString> &slots);
    void paintMarks(int page, QRectF shown, atrament::Rect bounds, atrament::Window &window) const;
    std::shared_ptr<const atrament::ImageData> pictureOf(const QString &slot, const QUrl &url, QSizeF logical,
                                                         float scale);

    QPointer<pdfview::PdfViewModel> m_model;
    std::vector<QMetaObject::Connection> m_connections;
    PdfPagesLook m_look;
    pdfgeometry::Viewport m_viewport;
    pdfview::PdfPagePictures m_pictures;
    QHash<QString, Shown> m_shown;
    QHash<int, atrament::Rect> m_pages;
    QSet<int> m_details;
};

} // namespace brulion::views::atr
