#include "docscan/scanpdf.h"

#include <QString>

namespace brulion::docscan {

namespace {

int be16(QByteArrayView data, qsizetype at)
{
    return (quint8(data[at]) << 8) | quint8(data[at + 1]);
}

/// A start-of-frame marker (SOF0 … SOF15; not DHT C4, JPG C8 or DAC CC).
bool isFrame(quint8 marker)
{
    return marker >= 0xc0 && marker <= 0xcf && marker != 0xc4 && marker != 0xc8 && marker != 0xcc;
}

/// The frame header at `at` (its marker): the picture's size and components; std::nullopt when it
/// is cut short or says nothing.
std::optional<JpegInfo> frameAt(QByteArrayView jpeg, qsizetype at)
{
    if (at + 10 > jpeg.size())
        return std::nullopt;
    const JpegInfo info{be16(jpeg, at + 7), be16(jpeg, at + 5), quint8(jpeg[at + 9])};
    if (info.width <= 0 || info.height <= 0 || info.components <= 0)
        return std::nullopt;
    return info;
}

/// A number as PDF writes it: two decimals (a hundredth of a point).
QByteArray number(double v)
{
    return QByteArray::number(v, 'f', 2);
}

/// The PDF being written, with the offset of each object.
class Writer {
public:
    QByteArray out;
    QList<qsizetype> offsets; ///< object n at offsets[n - 1]

    void object(int n, const QByteArray &body)
    {
        while (offsets.size() < n)
            offsets.append(0);
        offsets[n - 1] = out.size();
        out += QByteArray::number(n) + " 0 obj\n" + body + "\nendobj\n";
    }
    void stream(int n, const QByteArray &dictionary, QByteArrayView data)
    {
        QByteArray body = "<< " + (dictionary.isEmpty() ? QByteArray() : dictionary + " ") + "/Length "
                          + QByteArray::number(data.size()) + " >>\nstream\n";
        body += data;
        body += "\nendstream";
        object(n, body);
    }
    void finish()
    {
        const qsizetype xref = out.size();
        out += "xref\n0 " + QByteArray::number(offsets.size() + 1) + "\n0000000000 65535 f \n";
        for (const qsizetype o : std::as_const(offsets))
            out += QByteArray::number(o).rightJustified(10, '0') + " 00000 n \n";
        out += "trailer\n<< /Size " + QByteArray::number(offsets.size() + 1) + " /Root 1 0 R /Info 2 0 R >>\n";
        out += "startxref\n" + QByteArray::number(xref) + "\n%%EOF\n";
    }
};

} // namespace

std::optional<JpegInfo> jpegInfo(QByteArrayView jpeg)
{
    if (jpeg.size() < 4 || quint8(jpeg[0]) != 0xff || quint8(jpeg[1]) != 0xd8)
        return std::nullopt;
    qsizetype at = 2;
    while (at + 4 <= jpeg.size()) {
        if (quint8(jpeg[at]) != 0xff)
            return std::nullopt;
        const quint8 marker = quint8(jpeg[at + 1]);
        const int length = be16(jpeg, at + 2);
        if (isFrame(marker))
            return frameAt(jpeg, at);
        at += 2 + length;
    }
    return std::nullopt;
}

QSizeF pdfPageSize(int width, int height)
{
    if (width <= 0 || height <= 0)
        return {};
    if (width >= height)
        return {PdfLongSide, PdfLongSide * height / width};
    return {PdfLongSide * width / height, PdfLongSide};
}

QByteArray scanPdf(const QList<QByteArray> &pages)
{
    QList<JpegInfo> infos;
    for (const QByteArray &page : pages) {
        const std::optional<JpegInfo> info = jpegInfo(page);
        if (!info)
            return {};
        infos.append(*info);
    }
    if (infos.isEmpty())
        return {};
    // 1 the catalogue, 2 the information, 3 the page tree; then a page, its content and its
    // picture for each page.
    Writer w;
    w.out = "%PDF-1.4\n%\xe2\xe3\xcf\xd3\n";
    w.object(1, "<< /Type /Catalog /Pages 3 0 R >>");
    w.object(2, "<< /Producer (Brulion) >>");
    QByteArray kids;
    for (int i = 0; i < infos.size(); ++i)
        kids += (i ? " " : "") + QByteArray::number(4 + 3 * i) + " 0 R";
    w.object(3, "<< /Type /Pages /Kids [" + kids + "] /Count " + QByteArray::number(infos.size()) + " >>");
    for (int i = 0; i < infos.size(); ++i) {
        const JpegInfo &info = infos.at(i);
        const QSizeF size = pdfPageSize(info.width, info.height);
        const int page = 4 + 3 * i;
        w.object(page, "<< /Type /Page /Parent 3 0 R /MediaBox [0 0 " + number(size.width()) + " "
                               + number(size.height()) + "] /Resources << /XObject << /Im0 "
                               + QByteArray::number(page + 2) + " 0 R >> >> /Contents " + QByteArray::number(page + 1)
                               + " 0 R >>");
        const QByteArray content = "q " + number(size.width()) + " 0 0 " + number(size.height()) + " 0 0 cm /Im0 Do Q";
        w.stream(page + 1, {}, content);
        const QByteArray space = info.components == 1   ? "/DeviceGray"
                                 : info.components == 4 ? "/DeviceCMYK"
                                                        : "/DeviceRGB";
        w.stream(page + 2,
                 "/Type /XObject /Subtype /Image /Width " + QByteArray::number(info.width) + " /Height "
                         + QByteArray::number(info.height) + " /ColorSpace " + space
                         + " /BitsPerComponent 8 /Filter /DCTDecode",
                 pages.at(i));
    }
    w.finish();
    return w.out;
}

} // namespace brulion::docscan
