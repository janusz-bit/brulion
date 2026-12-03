#include "qtpicturecodec.h"

#include "picturecodec.h"

#include <QBuffer>
#include <QHash>
#include <QImage>
#include <QImageReader>
#include <QImageWriter>
#include <QMutex>
#include <QMutexLocker>

#include <algorithm>
#include <cstring>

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

    QSize size(QIODevice *device, const QByteArray &format) override
    {
        if (!device || !device->isReadable())
            return {};
        const qint64 start = device->pos();
        QImageReader reader(device, readerFormat(format));
        reader.setDecideFormatFromContent(true);
        QSize size = reader.size();
        if (size.isValid() && reader.transformation().testFlag(QImageIOHandler::TransformationRotate90))
            size.transpose();
        if (!device->isSequential())
            device->seek(start);
        return size.isValid() && !size.isEmpty() ? size : QSize();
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
