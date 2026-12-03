#include "qtpicturecodec.h"

#include "picturecodec.h"

#include <QBuffer>
#include <QHash>
#include <QImage>
#include <QImageReader>
#include <QImageWriter>
#include <QMutex>
#include <QMutexLocker>
#include <QXmlStreamReader>

#include <algorithm>
#include <cmath>
#include <cstring>
#include <optional>

namespace brulion::platform {

namespace {

util::Pixels pixelsOf(QImage image)
{
    image = image.convertToFormat(QImage::Format_RGBA8888_Premultiplied);
    if (image.isNull())
        return {};
    util::Pixels p = util::makePixels(image.width(), image.height());
    for (int y = 0; y < image.height(); ++y)
        std::memcpy(p.at(0, y), image.constScanLine(y), std::size_t(image.width()) * 4);
    return p;
}

QImage imageOf(const util::Pixels &pixels)
{
    if (pixels.isNull())
        return {};
    QImage image(pixels.width, pixels.height, QImage::Format_RGBA8888_Premultiplied);
    for (int y = 0; y < pixels.height; ++y)
        std::memcpy(image.scanLine(y), pixels.at(0, y), std::size_t(pixels.width) * 4);
    return image;
}

/// A document of the root <svg> element's width, height and viewBox only (nullopt: the file does
/// not start with an <svg> element, or is not well-formed up to it).
std::optional<QByteArray> svgRootOnly(QIODevice *device)
{
    QXmlStreamReader xml(device);
    while (!xml.atEnd()) {
        switch (xml.readNext()) {
        case QXmlStreamReader::StartElement: {
            if (xml.name() != QLatin1StringView("svg"))
                return std::nullopt;
            const QXmlStreamAttributes attributes = xml.attributes();
            QString doc = QStringLiteral("<svg xmlns=\"http://www.w3.org/2000/svg\"");
            for (const QString &name : {QStringLiteral("width"), QStringLiteral("height"), QStringLiteral("viewBox")}) {
                if (attributes.hasAttribute(name))
                    doc += u' ' + name
                           + QStringLiteral("=\"") + attributes.value(name).toString().toHtmlEscaped() + u'"';
            }
            doc += QStringLiteral("/>");
            return doc.toUtf8();
        }
        case QXmlStreamReader::Invalid: return std::nullopt;
        default: break;
        }
    }
    return std::nullopt;
}

QSize readerSize(QImageReader &reader)
{
    const QSize size = reader.size();
    return size.isValid() && !size.isEmpty() ? size : QSize();
}

/// readerSize() as the picture is shown: a photo stored sideways (its EXIF orientation a quarter
/// turn) upright, as the editor's and the picture view's `Image.autoTransform` draw it.
QSize shownSize(QImageReader &reader)
{
    const QSize size = readerSize(reader);
    return reader.transformation().testFlag(QImageIOHandler::TransformationRotate90) ? size.transposed() : size;
}

/// An SVG's size by Qt's SVG reader: the root's width, height and viewBox as a document of their
/// own (a 2.4 MB drawing parsed whole for its size: 0.6 s on a phone-class CPU), the whole document
/// only when the root leaves the size to the drawing, up to MaxFullSvgBytes.
QSize svgSize(QIODevice *device)
{
    const qint64 start = device->pos();
    if (std::optional<QByteArray> root = svgRootOnly(device)) {
        QBuffer buffer(&*root);
        if (buffer.open(QIODevice::ReadOnly)) {
            QImageReader reader(&buffer, "svg");
            // Empty: the size comes from the drawing's bounds (no viewBox, no absolute width and
            // height) — only the whole document has it.
            if (const QSize size = readerSize(reader); size.isValid())
                return size;
        }
    }
    if (device->size() - start > MaxFullSvgBytes || !device->seek(start))
        return {};
    QImageReader reader(device, "svg");
    return readerSize(reader);
}

// QImageReader's formats as file suffixes name them ("jpg" is its "jpeg").
QByteArray readerFormat(const QByteArray &format)
{
    const QByteArray f = format.toLower();
    return f == "jpg" ? QByteArrayLiteral("jpeg") : f;
}

class QtPictureCodec final : public PictureCodec {
public:
    util::Pixels decode(QByteArrayView bytes, const QByteArray &format, int maxSide) override
    {
        QBuffer buffer;
        buffer.setData(bytes.toByteArray());
        buffer.open(QIODevice::ReadOnly);
        QImageReader reader(&buffer, readerFormat(format));
        reader.setDecideFormatFromContent(true);
        reader.setAutoTransform(true); // (a phone's photo the way up it was taken)
        // Scaled while read where the reader can (Qt scales the file's pixels, then turns them).
        const QSize stored = reader.size();
        if (maxSide > 0 && stored.isValid() && std::max(stored.width(), stored.height()) > maxSide)
            reader.setScaledSize(stored.scaled(maxSide, maxSide, Qt::KeepAspectRatio));
        QImage image = reader.read();
        if (image.isNull())
            return {};
        if (maxSide > 0 && std::max(image.width(), image.height()) > maxSide)
            image = image.scaled(maxSide, maxSide, Qt::KeepAspectRatio, Qt::SmoothTransformation);
        return pixelsOf(std::move(image));
    }

    util::Pixels decodeAt(QByteArrayView bytes, const QByteArray &format, QSize shown) override
    {
        if (!shown.isValid() || shown.isEmpty())
            return {};
        QBuffer buffer;
        buffer.setData(bytes.toByteArray());
        buffer.open(QIODevice::ReadOnly);
        QImageReader reader(&buffer, readerFormat(format));
        reader.setDecideFormatFromContent(true);
        reader.setAutoTransform(true);
        // (Qt scales the file's pixels, then turns them.)
        const bool turned = reader.transformation() & QImageIOHandler::TransformationRotate90;
        reader.setScaledSize(turned ? shown.transposed() : shown);
        QImage image = reader.read();
        if (image.isNull())
            return {};
        if (image.size() != shown) // (a reader that does not scale)
            image = image.scaled(shown, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
        return pixelsOf(std::move(image));
    }

    PictureFrames frames(QByteArrayView bytes, const QByteArray &format, QSize shown, qint64 maxBytes,
                         int maxFrames) override
    {
        QBuffer buffer;
        buffer.setData(bytes.toByteArray());
        buffer.open(QIODevice::ReadOnly);
        QImageReader reader(&buffer, readerFormat(format));
        reader.setDecideFormatFromContent(true);
        reader.setAutoTransform(true);
        if (!reader.supportsAnimation() || reader.imageCount() == 1)
            return {};
        PictureFrames out;
        QSize target = shown;
        const bool turned = reader.transformation() & QImageIOHandler::TransformationRotate90;
        const int count = reader.imageCount(); // (0: not known before reading)
        if (target.isValid() && !target.isEmpty() && count > 1) {
            // More pixels than an animation may hold: every frame smaller, fitted into that.
            const qint64 frame = qint64(target.width()) * target.height() * 4;
            const qint64 total = frame * std::min(count, maxFrames);
            if (total > maxBytes) {
                const double f = std::sqrt(double(maxBytes) / double(total));
                target = QSize(std::max(1, int(target.width() * f)), std::max(1, int(target.height() * f)));
                out.fitted = true;
            }
        }
        if (target.isValid() && !target.isEmpty())
            reader.setScaledSize(turned ? target.transposed() : target);
        qint64 used = 0;
        while (out.frames.size() < maxFrames) {
            QImage picture = reader.read();
            if (picture.isNull())
                break;
            used += qint64(picture.width()) * picture.height() * 4;
            if (used > maxBytes && !out.frames.isEmpty())
                break;
            int delay = reader.nextImageDelay();
            if (delay < 20)
                delay = 100;
            out.frames.append({pixelsOf(std::move(picture)), delay});
        }
        return out;
    }

    QSize size(QIODevice *device, const QByteArray &format) override
    {
        if (!device || !device->isReadable())
            return {};
        const qint64 start = device->pos();
        const QSize size = sizeFrom(device, readerFormat(format));
        if (!device->isSequential())
            device->seek(start);
        return size;
    }

    bool canDecode(const QByteArray &format) override
    {
        // A reader of that format on an empty buffer, without guessing: only the plugins that name
        // the format are loaded (QImageReader::supportedImageFormats() loads every one). Plugins
        // never change while the process runs: asked once per format.
        const QByteArray f = readerFormat(format);
        if (f.isEmpty())
            return false;
        const QMutexLocker lock(&m_mutex);
        if (const auto it = m_known.constFind(f); it != m_known.cend())
            return *it;
        QBuffer empty;
        empty.open(QIODevice::ReadOnly);
        QImageReader reader(&empty, f);
        reader.setAutoDetectImageFormat(false);
        reader.canRead();
        const bool readable = reader.error() != QImageReader::UnsupportedFormatError;
        m_known.insert(f, readable);
        return readable;
    }

    QByteArray encode(const util::Pixels &pixels, const QByteArray &format, int quality) override
    {
        const QImage image = imageOf(pixels);
        QByteArray out;
        QBuffer buffer(&out);
        if (image.isNull() || !buffer.open(QIODevice::WriteOnly))
            return {};
        QImageWriter writer(&buffer, readerFormat(format));
        writer.setQuality(quality);
        // (JPEG keeps no alpha: the caller flattens a picture first.)
        const bool opaque = readerFormat(format) == "jpeg";
        if (!writer.write(opaque ? image.convertToFormat(QImage::Format_RGB888) : image))
            return {};
        return out;
    }

private:
    QSize sizeFrom(QIODevice *device, const QByteArray &format)
    {
        if (format == "svg")
            return svgSize(device);
        if (format == "svgz") {
            if (device->size() - device->pos() > MaxFullSvgBytes)
                return {};
            QImageReader reader(device, "svgz");
            return readerSize(reader);
        }
        // The name's format first, without guessing (guessing asks every image plugin Qt has,
        // loading them all); a picture whose content is of another format, by its content.
        if (!format.isEmpty() && canDecode(format)) {
            const qint64 start = device->pos();
            QImageReader named(device, format);
            named.setAutoDetectImageFormat(false);
            if (named.canRead())
                return shownSize(named);
            if (device->isSequential() || !device->seek(start))
                return {};
        }
        QImageReader reader(device);
        return shownSize(reader);
    }

    QMutex m_mutex;
    QHash<QByteArray, bool> m_known;
};

} // namespace

void installQtPictureCodec()
{
    static const std::shared_ptr<PictureCodec> codec = std::make_shared<QtPictureCodec>();
    setPictureCodec(codec);
}

} // namespace brulion::platform
