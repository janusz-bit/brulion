#include "io/picturefile_p.h"

#include <algorithm>

namespace brulion::io::detail {

namespace {

quint32 be32(QByteArrayView b, qsizetype at)
{
    return quint32(quint8(b[at])) << 24 | quint32(quint8(b[at + 1])) << 16 | quint32(quint8(b[at + 2])) << 8
           | quint32(quint8(b[at + 3]));
}

quint16 be16(QByteArrayView b, qsizetype at)
{
    return quint16(quint8(b[at]) << 8 | quint8(b[at + 1]));
}

std::optional<PictureFileInfo> readPng(QByteArrayView b)
{
    // The signature, then the IHDR chunk first: its width and height.
    if (b.size() < 24 || b.sliced(12, 4) != QByteArrayView("IHDR"))
        return std::nullopt;
    const quint32 width = be32(b, 16);
    const quint32 height = be32(b, 20);
    if (width == 0 || height == 0 || width > 0x7fffffff || height > 0x7fffffff)
        return std::nullopt;
    return PictureFileInfo{QStringLiteral("png"), QSize(int(width), int(height)), 1};
}

/// TIFF data's numbers in its byte order ("II": little-endian, "MM": big).
struct Tiff {
    QByteArrayView bytes;
    bool little = false;
    quint16 u16(qsizetype at) const
    {
        return little ? quint16(quint8(bytes[at]) | quint8(bytes[at + 1]) << 8) : be16(bytes, at);
    }
    quint32 u32(qsizetype at) const { return little ? quint32(u16(at)) | quint32(u16(at + 2)) << 16 : be32(bytes, at); }
};

/// The Orientation tag (0x0112) among the IFD at `ifd`; 1 when it has none or is cut short.
int orientationIn(const Tiff &t, quint32 ifd)
{
    if (ifd + 2 > quint32(t.bytes.size()))
        return 1;
    for (int i = 0, count = t.u16(ifd); i < count; ++i) {
        const qsizetype entry = qsizetype(ifd) + 2 + i * 12;
        if (entry + 12 > t.bytes.size())
            return 1;
        if (t.u16(entry) == 0x0112) {
            const int value = t.u16(entry + 8); // (a SHORT: in the value field's first two bytes)
            return value >= 1 && value <= 8 ? value : 1;
        }
    }
    return 1;
}

/// The Orientation of IFD0 of an APP1 segment's TIFF data (after "Exif\0\0"); 1 when it has
/// none or cannot be read.
int exifOrientation(QByteArrayView tiff)
{
    const QByteArrayView order = tiff.first(std::min<qsizetype>(2, tiff.size()));
    if (tiff.size() < 8 || (order != QByteArrayView("II") && order != QByteArrayView("MM")))
        return 1;
    const Tiff t{tiff, order == QByteArrayView("II")};
    return orientationIn(t, t.u32(4));
}

/// A JPEG segment: its marker, its data (after the length) and where the next one starts.
struct Segment {
    quint8 marker = 0;
    QByteArrayView data;
    qsizetype next = 0;
};

/// The segment at `at` (fill bytes before it skipped); nullopt at the scan, the end or bytes cut
/// short — a frame header comes before the scan.
/// Past the fill bytes (FF FF…) before a marker.
qsizetype skipFill(QByteArrayView b, qsizetype at)
{
    while (at + 1 < b.size() && quint8(b[at]) == 0xff && quint8(b[at + 1]) == 0xff)
        ++at;
    return at;
}

std::optional<Segment> segmentAt(QByteArrayView b, qsizetype at)
{
    at = skipFill(b, at);
    if (at + 4 > b.size() || quint8(b[at]) != 0xff)
        return std::nullopt;
    const quint8 marker = quint8(b[at + 1]);
    const quint16 length = be16(b, at + 2);
    if (marker == 0xd9 || marker == 0xda || length < 2 || at + 2 + length > b.size())
        return std::nullopt;
    return Segment{marker, b.sliced(at + 4, length - 2), at + 2 + length};
}

/// A frame header: SOF0–SOF15 but DHT (C4), JPG (C8) and DAC (CC).
bool isFrame(quint8 marker)
{
    return marker >= 0xc0 && marker <= 0xcf && marker != 0xc4 && marker != 0xc8 && marker != 0xcc;
}

std::optional<PictureFileInfo> readJpeg(QByteArrayView b)
{
    int orientation = 1;
    for (std::optional<Segment> s = segmentAt(b, 2); s; s = segmentAt(b, s->next)) {
        if (s->marker == 0xe1 && s->data.startsWith(QByteArrayView("Exif\0\0", 6)))
            orientation = exifOrientation(s->data.sliced(6));
        if (!isFrame(s->marker))
            continue;
        // Its precision, then its height and width.
        const QSize size = s->data.size() >= 5 ? QSize(be16(s->data, 3), be16(s->data, 1)) : QSize();
        if (size.isEmpty())
            return std::nullopt;
        return PictureFileInfo{QStringLiteral("jpeg"), size, orientation};
    }
    return std::nullopt;
}

} // namespace

std::optional<PictureFileInfo> readPictureFileInfo(QByteArrayView bytes)
{
    if (bytes.startsWith(QByteArrayView("\x89PNG\r\n\x1a\n", 8)))
        return readPng(bytes);
    if (bytes.startsWith(QByteArrayView("\xff\xd8", 2)))
        return readJpeg(bytes);
    return std::nullopt;
}

PictureTurn pictureTurn(int orientation)
{
    switch (orientation) {
    case 2: return {0, true};
    case 3: return {180, false};
    case 4: return {180, true};
    case 5: return {270, true};
    case 6: return {90, false};
    case 7: return {90, true};
    case 8: return {270, false};
    default: return {};
    }
}

} // namespace brulion::io::detail
