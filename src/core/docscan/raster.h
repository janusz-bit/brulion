// brulion::docscan — a document photographed and scanned (docs/UI.md "Photo and scan"): the pixels
// the module works on. Its own two kinds of image, plain buffers with no QtGui (the app turns a
// QImage into one and back, src/app/scan/scanimage.h): Rgb (0xAARRGGBB, as QImage's ARGB32) and
// Gray (one byte a pixel). Pure, any thread.
#pragma once

#include <QByteArray>
#include <QList>
#include <QtGlobal>

namespace brulion::docscan {

/// Colour pixels row by row from the top left, 0xAARRGGBB each (alpha ignored).
struct Rgb {
    int width = 0;
    int height = 0;
    QList<quint32> pixels; ///< width × height

    /// A width × height image of `fill`.
    static Rgb filled(int width, int height, quint32 fill);
    bool isNull() const { return width <= 0 || height <= 0 || pixels.size() != qsizetype(width) * height; }
    quint32 at(int x, int y) const { return pixels.at(qsizetype(y) * width + x); }
    void set(int x, int y, quint32 v) { pixels[qsizetype(y) * width + x] = v; }
};

/// Gray pixels row by row from the top left, 0 black … 255 white.
struct Gray {
    int width = 0;
    int height = 0;
    QByteArray pixels; ///< width × height

    /// A width × height image of `fill`.
    static Gray filled(int width, int height, quint8 fill);
    bool isNull() const { return width <= 0 || height <= 0 || pixels.size() != qsizetype(width) * height; }
    quint8 at(int x, int y) const { return quint8(pixels.at(qsizetype(y) * width + x)); }
    void set(int x, int y, quint8 v) { pixels[qsizetype(y) * width + x] = char(v); }
};

/// 0xFFRRGGBB of three channels (each clamped to 0 … 255).
quint32 rgb(int r, int g, int b);
inline int red(quint32 p)
{
    return int((p >> 16) & 0xff);
}
inline int green(quint32 p)
{
    return int((p >> 8) & 0xff);
}
inline int blue(quint32 p)
{
    return int(p & 0xff);
}
/// The pixel's brightness (ITU-R BT.601 weights, as QImage's grayscale), 0 … 255.
int luma(quint32 p);

/// `image` in gray (luma()).
Gray toGray(const Rgb &image);
/// `image` as colour again (each gray pixel in all three channels).
Rgb toRgb(const Gray &image);
/// `image` made smaller, its longer side at most `maxSide` (≥ 1): each pixel the mean of the pixels
/// it covers. The image itself when it is that small already; a null image stays null.
Gray shrunk(const Gray &image, int maxSide);
/// `image` blurred by a 3 × 3 box (the edge pixels repeated).
Gray blurred(const Gray &image);
/// The image's brightness at (x, y) between its pixels' centres (bilinear; outside it the nearest
/// edge pixel's).
double sample(const Gray &image, double x, double y);
/// The colour at (x, y) between the pixels' centres (bilinear per channel; outside it the nearest
/// edge pixel's).
quint32 sample(const Rgb &image, double x, double y);

} // namespace brulion::docscan
