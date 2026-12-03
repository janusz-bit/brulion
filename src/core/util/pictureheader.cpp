#include "pictureheader.h"

#include <QBuffer>
#include <QByteArray>
#include <QIODevice>

#include <cstdint>

namespace brulion::util {

namespace {

std::uint32_t be16(const char *p)
{
    return (std::uint32_t(std::uint8_t(p[0])) << 8) | std::uint8_t(p[1]);
}

std::uint32_t be32(const char *p)
{
    return (be16(p) << 16) | be16(p + 2);
}

std::uint32_t le16(const char *p)
{
    return (std::uint32_t(std::uint8_t(p[1])) << 8) | std::uint8_t(p[0]);
}

std::uint32_t le24(const char *p)
{
    return le16(p) | (std::uint32_t(std::uint8_t(p[2])) << 16);
}

std::uint32_t le32(const char *p)
{
    return le16(p) | (le16(p + 2) << 16);
}

// A picture's side as read: within int and not zero, else none.
int side(std::uint64_t v)
{
    return v > 0 && v <= 0x7fffffff ? int(v) : 0;
}

PictureHeader png(const QByteArray &head)
{
    // The signature, then the IHDR chunk: its length (13), "IHDR", width, height.
    if (head.size() < 24 || head.mid(12, 4) != "IHDR")
        return {};
    return {PictureFormat::Png, side(be32(head.constData() + 16)), side(be32(head.constData() + 20)), 1};
}

PictureHeader gif(const QByteArray &head)
{
    if (head.size() < 10)
        return {};
    return {PictureFormat::Gif, side(le16(head.constData() + 6)), side(le16(head.constData() + 8)), 1};
}

PictureHeader bmp(const QByteArray &head)
{
    // BITMAPFILEHEADER (14 bytes), then a DIB header that starts with its own size: the OS/2
    // core header's 16-bit sides, the others' 32-bit (a negative height: rows from the top).
    if (head.size() < 26)
        return {};
    const char *dib = head.constData() + 14;
    const std::uint32_t size = le32(dib);
    if (size == 12)
        return {PictureFormat::Bmp, side(le16(dib + 4)), side(le16(dib + 6)), 1};
    if (size < 40)
        return {};
    const auto width = std::int64_t(std::int32_t(le32(dib + 4)));
    const auto height = std::int64_t(std::int32_t(le32(dib + 8)));
    return {PictureFormat::Bmp, width > 0 ? side(std::uint64_t(width)) : 0,
            side(std::uint64_t(height < 0 ? -height : height)), 1};
}

PictureHeader webp(const QByteArray &head)
{
    // RIFF, the size, "WEBP", the first chunk's fourcc and size, its data.
    if (head.size() < 30)
        return {};
    const QByteArray chunk = head.mid(12, 4);
    const char *d = head.constData() + 20;
    if (chunk == "VP8 ") {
        // A key frame: its 3-byte tag, the start code 9d 01 2a, 14-bit sides (2 bits of scale).
        if (std::uint8_t(d[3]) != 0x9d || std::uint8_t(d[4]) != 0x01 || std::uint8_t(d[5]) != 0x2a)
            return {};
        return {PictureFormat::Webp, side(le16(d + 6) & 0x3fff), side(le16(d + 8) & 0x3fff), 1};
    }
    if (chunk == "VP8L") {
        // The signature 0x2f, then width − 1 and height − 1 in 14 bits each.
        if (std::uint8_t(d[0]) != 0x2f)
            return {};
        const std::uint32_t bits = le32(d + 1);
        return {PictureFormat::Webp, side((bits & 0x3fff) + 1), side(((bits >> 14) & 0x3fff) + 1), 1};
    }
    if (chunk == "VP8X") // flags (4 bytes), then the canvas's width − 1 and height − 1 in 24 bits
        return {PictureFormat::Webp, side(le24(d + 4) + 1), side(le24(d + 7) + 1), 1};
    return {};
}

// EXIF's orientation in an APP1 segment's payload ("Exif\0\0" and a TIFF structure), as Qt's JPEG
// reader takes it: IFD0's tag 0x0112; 1 when there is none or it is not 1–8.
int exifOrientation(const QByteArray &app1)
{
    if (!app1.startsWith(QByteArrayView("Exif\0\0", 6)) || app1.size() < 6 + 8)
        return 1;
    const QByteArray tiff = app1.mid(6);
    const bool little = tiff.startsWith("II");
    if (!little && !tiff.startsWith("MM"))
        return 1;
    const auto u16 = [&](qsizetype at) { return little ? le16(tiff.constData() + at) : be16(tiff.constData() + at); };
    const auto u32 = [&](qsizetype at) { return little ? le32(tiff.constData() + at) : be32(tiff.constData() + at); };
    if (u16(2) != 42)
        return 1;
    const std::uint32_t ifd = u32(4);
    if (ifd < 8 || qsizetype(ifd) + 2 > tiff.size())
        return 1;
    const std::uint32_t count = u16(ifd);
    for (std::uint32_t k = 0; k < count; ++k) {
        const qsizetype entry = qsizetype(ifd) + 2 + qsizetype(k) * 12;
        if (entry + 12 > tiff.size())
            return 1;
        if (u16(entry) == 0x0112) {
            const std::uint32_t value = u16(entry + 8); // a SHORT, at the value field's start
            return value >= 1 && value <= 8 ? int(value) : 1;
        }
    }
    return 1;
}

// The JPEG's segments from after its SOI, up to the frame (SOF0–15 but DHT, JPG and DAC).
PictureHeader jpeg(QIODevice *device, qint64 start)
{
    int orientation = 1;
    bool exifSeen = false;
    char two[2];
    while (device->pos() - start < MaxPictureHeaderBytes) {
        // A marker: 0xFF (fill bytes of 0xFF may repeat) and its code.
        if (device->read(two, 1) != 1)
            return {};
        if (std::uint8_t(two[0]) != 0xff)
            return {};
        std::uint8_t code = 0xff;
        while (code == 0xff) {
            if (device->read(two, 1) != 1)
                return {};
            code = std::uint8_t(two[0]);
        }
        if (code == 0xd8 || code == 0x01 || (code >= 0xd0 && code <= 0xd7))
            continue; // no length
        if (code == 0xd9 || code == 0xda)
            return {}; // the end or the scan before any frame
        if (device->read(two, 2) != 2)
            return {};
        const std::uint32_t length = be16(two);
        if (length < 2)
            return {};
        const qint64 payload = length - 2;
        const bool frame = code >= 0xc0 && code <= 0xcf && code != 0xc4 && code != 0xc8 && code != 0xcc;
        if (frame) {
            const QByteArray sof = device->read(5);
            if (sof.size() < 5)
                return {};
            return {PictureFormat::Jpeg, side(be16(sof.constData() + 3)), side(be16(sof.constData() + 1)), orientation};
        }
        if (code == 0xe1 && !exifSeen) {
            const QByteArray app1 = device->read(payload);
            if (app1.size() < payload)
                return {};
            if (app1.startsWith(QByteArrayView("Exif\0\0", 6))) {
                exifSeen = true;
                orientation = exifOrientation(app1);
            }
            continue;
        }
        if (device->skip(payload) != payload)
            return {};
    }
    return {};
}

PictureHeader read(QIODevice *device)
{
    const qint64 start = device->pos();
    const QByteArray head = device->peek(32);
    if (head.startsWith("\x89PNG\r\n\x1a\n"))
        return png(head);
    if (head.startsWith("GIF87a") || head.startsWith("GIF89a"))
        return gif(head);
    if (head.startsWith("BM"))
        return bmp(head);
    if (head.startsWith("RIFF") && head.mid(8, 4) == "WEBP")
        return webp(head);
    if (head.startsWith("\xff\xd8")) {
        if (device->skip(2) != 2)
            return {};
        return jpeg(device, start);
    }
    return {};
}

} // namespace

PictureHeader readPictureHeader(QIODevice *device)
{
    if (!device || !device->isReadable())
        return {};
    const qint64 start = device->pos();
    const PictureHeader header = read(device);
    if (!device->isSequential())
        device->seek(start);
    return header;
}

PictureHeader readPictureHeader(QByteArrayView bytes)
{
    QByteArray copy = bytes.toByteArray();
    QBuffer buffer(&copy);
    buffer.open(QIODevice::ReadOnly);
    return readPictureHeader(&buffer);
}

} // namespace brulion::util
