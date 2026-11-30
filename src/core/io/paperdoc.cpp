#include "io/paperdoc_p.h"

#include "io/exporters_p.h"
#include "io/htmlrender_p.h"
#include "io/messages_p.h"

#include <QAbstractTextDocumentLayout>
#include <QBuffer>
#include <QColor>
#include <QFontDatabase>
#include <QFontMetricsF>
#include <QGuiApplication>
#include <QImageReader>
#include <QPagedPaintDevice>
#include <QPainter>
#include <QRegularExpression>
#include <QTextBlock>
#include <QTextCursor>
#include <QTextDocument>
#include <QTextList>
#include <QUrl>

#include <algorithm>
#include <cmath>
#include <concepts>
#include <optional>
#include <utility>

namespace brulion::io::detail {

using namespace Qt::StringLiterals;

namespace {

constexpr qreal CssDpi = 96;
constexpr qreal MmPerInch = 25.4;

/// A length on paper in CSS pixels (1/96 inch).
constexpr qreal cssPixels(qreal millimetres)
{
    return millimetres / MmPerInch * CssDpi;
}

/// The paper's style sheet (Qt's CSS subset), the HTML export's light colours.
QString styleSheet(const QString &mono)
{
    return uR"css(
body { color: #1f2430; }
h1 { font-size: 19pt; margin-top: 14px; margin-bottom: 8px; }
h1.title { font-size: 22pt; margin-top: 0px; margin-bottom: 6px; }
h2 { font-size: 15.5pt; margin-top: 14px; margin-bottom: 6px; }
h3 { font-size: 13pt; margin-top: 12px; margin-bottom: 4px; }
h4 { font-size: 11.5pt; margin-top: 10px; margin-bottom: 4px; }
h5, h6 { font-size: 10.5pt; margin-top: 8px; margin-bottom: 4px; }
p { margin-top: 0px; margin-bottom: 7px; }
li { margin-bottom: 2px; }
a { color: #2c6aa3; text-decoration: underline; }
.link { color: #2c6aa3; }
.missing { color: #7a5ea3; }
code { font-family: "MONO"; background-color: #f3eee2; }
pre { font-family: "MONO"; font-size: 9pt; background-color: #f3eee2; margin-top: 4px; margin-bottom: 9px; }
blockquote { color: #535a6a; margin-left: 18px; margin-right: 0px; }
.callout { background-color: #f6f2e8; margin-top: 6px; margin-bottom: 8px; }
.callout-title { font-weight: bold; }
.tags { color: #2c6aa3; }
.chip { color: #535a6a; font-size: 9pt; }
.due { color: #2b5f8f; }
.scheduled { color: #6a4f93; }
.reminder { color: #7a4f00; }
.alarm { color: #7a4f00; font-weight: bold; }
.recurrence { color: #2a6e44; }
.prop { color: #535a6a; font-size: 9pt; }
.cancelled { color: #535a6a; text-decoration: line-through; }
.done { color: #535a6a; }
.math { font-family: serif; }
div.math { text-align: center; }
.embed-title { color: #535a6a; font-weight: bold; }
.footnote { color: #535a6a; }
th { font-weight: bold; background-color: #f3eee2; }
.picture { text-align: center; }
)css"_s.replace(u"MONO"_s, mono);
}

/// QTextDocument that shows only the paper document's own pictures.
class PaperTextDocument final : public QTextDocument {
public:
    explicit PaperTextDocument(const QHash<QString, PaperPicture> *pictures) : m_pictures(pictures) { }

protected:
    QVariant loadResource(int type, const QUrl &name) override
    {
        if (type == QTextDocument::ImageResource) {
            const auto it = m_pictures->constFind(name.toString());
            if (it != m_pictures->constEnd())
                return it->image;
        }
        // Never a file, the app's resources or the network.
        return {};
    }

private:
    const QHash<QString, PaperPicture> *m_pictures;
};

} // namespace

QPageSize pageSizeOf(PaperSize size)
{
    return QPageSize(size == PaperSize::Letter ? QPageSize::Letter : QPageSize::A4);
}

namespace {

/// A picture through QImage: decoded (turned by its EXIF orientation), scaled to MaxPictureSide,
/// re-encoded when it is neither PNG nor JPEG (or was scaled or turned); an SVG rasterized at twice
/// its size on white, its dark colours' style sheet dropped. Its image beside it (the PDF paints
/// it); nullopt when it cannot be read.
std::optional<std::pair<PreparedPicture, QImage>> preparePicture(QByteArrayView bytes, QStringView mime)
{
    QImage image;
    QByteArray data;
    QString format;
    if (mime == u"image/svg+xml") {
        // The dark colours are a style sheet of media rules: the attributes hold the light ones.
        static const QRegularExpression style(u"<style\\b.*?</style>"_s,
                                              QRegularExpression::DotMatchesEverythingOption);
        QByteArray svg = QString::fromUtf8(bytes).remove(style).toUtf8();
        QBuffer buffer(&svg);
        QImageReader reader(&buffer, "svg"); // opens the buffer
        const QSize natural = reader.size();
        if (!reader.canRead() || natural.isEmpty())
            return std::nullopt;
        // Twice the size for print, at most 4000 px a side and 16 MP.
        const qreal scale = std::max(0.01, std::min({2.0, 4000.0 / std::max(natural.width(), natural.height()),
                                                     std::sqrt(16e6 / (qreal(natural.width()) * natural.height()))}));
        reader.setScaledSize((QSizeF(natural) * scale).toSize().expandedTo(QSize(1, 1)));
        reader.setBackgroundColor(Qt::white);
        image = reader.read();
        if (image.isNull())
            return std::nullopt;
        image.setDevicePixelRatio(qreal(image.width()) / natural.width());
        format = u"png"_s;
    } else {
        QByteArray copy = bytes.toByteArray();
        QBuffer buffer(&copy);
        QImageReader reader(&buffer); // opens the buffer
        reader.setAutoTransform(true);
        format = QString::fromLatin1(reader.format()).toLower();
        if (format == u"jpg")
            format = u"jpeg"_s;
        image = reader.read();
        if (image.isNull())
            return std::nullopt;
        // A JPEG turned by its EXIF orientation is embedded as drawn.
        if ((format == u"png" || format == u"jpeg") && !reader.transformation())
            data = std::move(copy);
    }
    constexpr int MaxSide = PaperDocument::MaxPictureSide;
    if (image.width() > MaxSide || image.height() > MaxSide) {
        image = image.scaled(MaxSide, MaxSide, Qt::KeepAspectRatio, Qt::SmoothTransformation);
        data.clear();
    }
    if (data.isEmpty() || (format != u"png" && format != u"jpeg")) {
        // Encoded anew: a JPEG without transparency as JPEG, anything else as PNG.
        const bool jpeg = format == u"jpeg" && !image.hasAlphaChannel();
        format = jpeg ? u"jpeg"_s : u"png"_s;
        QBuffer buffer(&data);
        if (buffer.open(QIODevice::WriteOnly | QIODevice::Truncate))
            image.save(&buffer, jpeg ? "JPEG" : "PNG", jpeg ? 90 : -1);
    }
    // Its own size in CSS pixels: a picture of a high-density screen at its logical size.
    const QSizeF size = QSizeF(image.size()) / std::max<qreal>(1, image.devicePixelRatio());
    return std::pair{PreparedPicture{std::move(data), std::move(format), size}, std::move(image)};
}

} // namespace

PicturePreparer qimagePicturePreparer()
{
    return [](QByteArrayView bytes, QStringView mime) -> std::optional<PreparedPicture> {
        auto prepared = preparePicture(bytes, mime);
        return prepared ? std::optional(std::move(prepared->first)) : std::nullopt;
    };
}

QSizeF paperTextArea(const QPageLayout &layout)
{
    const QRectF mm = layout.paintRect(QPageLayout::Millimeter);
    return {cssPixels(mm.width()), cssPixels(mm.height())};
}

PaperDocument::PaperDocument(const ExportInput &input, const QPageLayout &layout) : m_layout(layout)
{
    // (The images the PDF paints, in the order the paper HTML names its pictures.)
    QList<QImage> images;
    const PicturePreparer prepare = [&images](QByteArrayView bytes,
                                              QStringView mime) -> std::optional<PreparedPicture> {
        auto prepared = preparePicture(bytes, mime);
        if (!prepared)
            return std::nullopt;
        images.append(std::move(prepared->second));
        return std::move(prepared->first);
    };
    m_html = std::make_unique<PaperHtml>(input, paperTextArea(layout), prepare);
    for (auto it = m_html->pictures().cbegin(); it != m_html->pictures().cend(); ++it) {
        const qsizetype n = it.key().sliced(it.key().indexOf(u':') + 1).toLongLong() - 1;
        const PaperHtml::Picture &p = it.value();
        m_pictures.insert(it.key(), PaperPicture{images.value(n), p.data, p.format, p.size, p.alt});
    }
    m_document = std::make_unique<PaperTextDocument>(&m_pictures);
    m_document->setUndoRedoEnabled(false);
    QFont font = QGuiApplication::font();
    font.setPointSizeF(10.5);
    font.setStyleStrategy(QFont::PreferOutline);
    m_document->setDefaultFont(font);
    QTextOption option = m_document->defaultTextOption();
    option.setUseDesignMetrics(true);
    option.setWrapMode(QTextOption::WrapAtWordBoundaryOrAnywhere);
    m_document->setDefaultTextOption(option);
    m_document->setDocumentMargin(0);
    m_document->setDefaultStyleSheet(styleSheet(QFontDatabase::systemFont(QFontDatabase::FixedFont).family()));
    m_document->setMetaInformation(QTextDocument::DocumentTitle, m_html->title());
    m_document->setHtml(m_html->html());
    finish();
}

PaperDocument::~PaperDocument() = default;

QTextDocument *PaperDocument::document() const
{
    return m_document.get();
}

qreal PaperDocument::textWidth() const
{
    return m_html->textWidth();
}

void PaperDocument::finish()
{
    QTextDocument *doc = m_document.get();
    const qreal maxMargin = textWidth() * MaxIndentFraction;
    QTextCursor cursor(doc);
    for (QTextBlock block = doc->begin(); block.isValid(); block = block.next()) {
        if (QTextList *list = block.textList()) {
            QTextListFormat lf = list->format();
            if (lf.indent() > MaxListIndent) {
                lf.setIndent(MaxListIndent);
                list->setFormat(lf);
            }
            // A task: the checkbox as the item's marker.
            const QString text = block.text();
            const bool checked = text.startsWith(kCheckedMark);
            if (checked || text.startsWith(kUncheckedMark)) {
                cursor.setPosition(block.position());
                cursor.setPosition(block.position() + kCheckedMark.size(), QTextCursor::KeepAnchor);
                cursor.removeSelectedText();
                QTextBlockFormat bf = block.blockFormat();
                bf.setMarker(checked ? QTextBlockFormat::MarkerType::Checked : QTextBlockFormat::MarkerType::Unchecked);
                cursor.setBlockFormat(bf);
            }
        }
        QTextBlockFormat bf = block.blockFormat();
        bool changed = false;
        if (bf.leftMargin() > maxMargin) {
            bf.setLeftMargin(maxMargin);
            changed = true;
        }
        if (bf.indent() > MaxListIndent) {
            bf.setIndent(MaxListIndent);
            changed = true;
        }
        if (changed) {
            cursor.setPosition(block.position());
            cursor.setBlockFormat(bf);
        }
    }
}

int PaperDocument::paint(QPagedPaintDevice *device)
{
    QTextDocument *doc = m_document.get();
    if (!device)
        return 0;
    QPainter painter;
    if (!painter.begin(device))
        return 0;
    const qreal width = device->width();
    const qreal height = device->height();
    QFont footerFont = doc->defaultFont();
    footerFont.setPointSizeF(8.5);
    const QFontMetricsF footerMetrics(footerFont, device);
    const qreal footer = footerMetrics.height() * 2.2;
    const qreal bodyHeight = std::max<qreal>(1, height - footer);
    doc->documentLayout()->setPaintDevice(device);
    doc->setPageSize(QSizeF(width, bodyHeight));
    const int pages = std::max(1, doc->pageCount());
    for (int page = 0; page < pages; ++page) {
        if (page > 0 && !device->newPage())
            return page;
        painter.save();
        const QRectF view(0, page * bodyHeight, width, bodyHeight);
        painter.translate(0, -view.top());
        painter.setClipRect(view);
        QAbstractTextDocumentLayout::PaintContext context;
        context.clip = view;
        context.palette.setColor(QPalette::Text, QColor(0x1f, 0x24, 0x30));
        context.palette.setColor(QPalette::Link, QColor(0x2c, 0x6a, 0xa3));
        doc->documentLayout()->draw(&painter, context);
        painter.restore();
        if (pages > 1) {
            painter.setFont(footerFont);
            painter.setPen(QColor(0x53, 0x5a, 0x6a));
            painter.drawText(QRectF(0, height - footerMetrics.height(), width, footerMetrics.height()),
                             Qt::AlignHCenter | Qt::AlignBottom, u"%1 / %2"_s.arg(page + 1).arg(pages));
        }
    }
    painter.end();
    return pages;
}

} // namespace brulion::io::detail
