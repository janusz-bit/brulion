#include "scanimage.h"

#include <QBuffer>
#include <QImageReader>
#include <QImageWriter>
#include <QPainter>
#include <QPolygonF>
#include <QTransform>

#include <cstring>

using namespace Qt::StringLiterals;

namespace brulion::scan {

QImage readPhoto(const QString &file, int maxSide, QString *error)
{
    QImageReader reader(file);
    reader.setAutoTransform(true); // a phone's photo, the way up it was taken
    QImage image = reader.read();
    if (image.isNull()) {
        if (error)
            *error = reader.errorString();
        return {};
    }
    if (std::max(image.width(), image.height()) > maxSide)
        image = image.scaled(maxSide, maxSide, Qt::KeepAspectRatio, Qt::SmoothTransformation);
    return image;
}

docscan::Rgb rasterOf(const QImage &image)
{
    if (image.isNull())
        return {};
    QImage rgb(image.size(), QImage::Format_RGB32);
    rgb.fill(Qt::white);
    {
        QPainter p(&rgb);
        p.drawImage(0, 0, image);
    }
    docscan::Rgb out = docscan::Rgb::filled(rgb.width(), rgb.height(), 0);
    for (int y = 0; y < rgb.height(); ++y)
        std::memcpy(out.pixels.data() + qsizetype(y) * rgb.width(), rgb.constScanLine(y), size_t(rgb.width()) * 4);
    return out;
}

QImage imageOf(const docscan::Rgb &raster)
{
    if (raster.isNull())
        return {};
    QImage out(raster.width, raster.height, QImage::Format_RGB32);
    for (int y = 0; y < raster.height; ++y)
        std::memcpy(out.scanLine(y), raster.pixels.constData() + qsizetype(y) * raster.width, size_t(raster.width) * 4);
    return out;
}

QByteArray jpegOf(const QImage &page, int quality)
{
    if (page.isNull())
        return {};
    QByteArray out;
    QBuffer buffer(&out);
    buffer.open(QIODevice::WriteOnly);
    QImageWriter writer(&buffer, "jpeg");
    writer.setQuality(quality);
    const QImage image = page.allGray() ? page.convertToFormat(QImage::Format_Grayscale8) : page;
    if (!writer.write(image))
        return {};
    return out;
}

bool writeSamplePhoto(const QString &file, QSize size, const docscan::Quad &corners, bool sideways)
{
    QImage photo(size, QImage::Format_RGB32);
    photo.fill(QColor(70, 52, 40)); // a desk
    QPainter p(&photo);
    p.setRenderHint(QPainter::Antialiasing);
    // The desk's grain.
    for (int y = 0; y < size.height(); y += 7)
        p.fillRect(QRect(0, y, size.width(), 2), QColor(62, 46, 35));
    const QPolygonF sheet{QRectF(0, 0, 210, 297)};
    const QPolygonF onPhoto{QList<QPointF>(corners.begin(), corners.end())};
    QTransform perspective;
    if (!QTransform::quadToQuad(sheet, onPhoto, perspective))
        return false;
    p.setTransform(perspective);
    p.fillRect(QRectF(0, 0, 210, 297), QColor(240, 238, 230));
    p.setPen(QPen(QColor(190, 200, 215), 0.6));
    for (int x = 20; x < 210; x += 20)
        p.drawLine(QPointF(x, 0), QPointF(x, 297));
    for (int y = 20; y < 297; y += 20)
        p.drawLine(QPointF(0, y), QPointF(210, y));
    for (int y = 54; y < 250; y += 12) {
        for (int x = 26; x < 180; x += 36)
            p.fillRect(QRectF(x, y, 30, 3), QColor(40, 40, 50));
    }
    for (const QRectF &mark :
         {QRectF(10, 10, 20, 20), QRectF(180, 10, 20, 20), QRectF(180, 267, 20, 20), QRectF(10, 267, 20, 20)})
        p.fillRect(mark, QColor(15, 15, 20));
    p.end();
    QImageWriter writer(file, "jpeg");
    writer.setQuality(90);
    if (!sideways)
        return writer.write(photo);
    // Stored turned back by a quarter, with the orientation that turns it upright again.
    writer.setTransformation(QImageIOHandler::TransformationRotate90);
    return writer.write(photo.transformed(QTransform().rotate(-90)));
}

} // namespace brulion::scan
