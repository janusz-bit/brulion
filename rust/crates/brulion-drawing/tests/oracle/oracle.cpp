// The C++ drawing module's LZ-String, palette and freehand outline for the Rust port's differential
// test (tests/oracle/generate.py). Build (inside `nix develop`, after `scripts/dev-build.sh
// brulion_core_drawing` made build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core oracle.cpp build-clang/src/core/drawing/libbrulion_core_drawing.a \
//       build-clang/3rdparty/miniz/libbrulion_miniz.a build-clang/src/core/util/libbrulion_core_util.a \
//       -o oracle $(pkg-config --libs Qt6Core)
// Each stdin line is "<mode> <input as hex>" (fields joined by U+001F); each output line the hex of
// the answer's UTF-8: fields joined by U+001F, records by U+001E.
#include "drawing/lzstring.h"
#include "drawing/palette.h"
#include "drawing/stroke.h"

#include <QByteArray>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion::drawing;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString hexUnits(QStringView s)
{
    QString out;
    for (const QChar c : s)
        out += QString::number(c.unicode(), 16).rightJustified(4, u'0');
    return out;
}

QString answer(const QString &mode, const QByteArray &bytes)
{
    const QString input = QString::fromUtf8(bytes);
    const QStringList f = input.split(F);
    if (mode == u"outline") { // width, simulate, last, then "x,y,p" points
        OutlineOptions o;
        o.size = f.value(0).toDouble() * 4.25;
        o.simulatePressure = f.value(1) == u"1";
        o.last = f.value(2) == u"1";
        QList<StrokePoint> points;
        for (const QString &p : f.mid(3)) {
            const QStringList c = p.split(u',');
            points.append({c.value(0).toDouble(), c.value(1).toDouble(), c.value(2).toDouble()});
        }
        const QList<QPointF> outline = strokeOutline(points, o);
        return QString::number(outline.size()) + F + outlineToSvgPath(outline) + F + outlineToSvgPath(outline, 10.5, -3.25);
    }
    if (mode == u"number") {
        const double v = input.toDouble();
        QString out;
        for (int d = 0; d <= 4; ++d)
            out += formatNumber(v, d) + F;
        return out;
    }
    if (mode == u"lz") { // UTF-16 units as hex
        QString s;
        for (qsizetype i = 0; i + 4 <= input.size(); i += 4)
            s.append(QChar(char16_t(input.mid(i, 4).toUShort(nullptr, 16))));
        const QString b64 = lzstring::compressToBase64(s);
        const std::optional<QString> back = lzstring::decompressFromBase64(b64);
        return b64 + F + (back ? hexUnits(*back) : u"-"_s);
    }
    if (mode == u"lzd") { // base64, max units
        const std::optional<QString> back = lzstring::decompressFromBase64(f.value(0), f.value(1).toLongLong());
        return back ? hexUnits(*back) : u"-"_s;
    }
    if (mode == u"color") {
        const std::optional<Rgba> c = parseColor(input);
        QString out = c ? colorName(*c) + F + colorName(darkRgba(*c)) : u"-"_s;
        out += R + darkColor(input, u"brak"_s) + F + displayPaper(input, false) + F + displayPaper(input, true) + F
               + displayRule(false, input) + F + displayRule(true, input);
        for (const int opacity : {-5, 0, 30, 40, 81, 100, 130}) {
            Stroke pen;
            pen.color = input;
            pen.opacity = opacity;
            Stroke marker = pen;
            marker.tool = Tool::Highlighter;
            for (const bool dark : {false, true}) {
                const Ink a = displayInk(pen, dark);
                const Ink b = displayInk(marker, dark);
                out += F + a.color + u'/' + QString::number(a.opacity) + u' ' + b.color + u'/' + QString::number(b.opacity);
            }
        }
        if (c) {
            out += R + QString::number(luminance(*c), 'g', 17) + F
                   + QString::number(contrast(*c, Rgba{18, 18, 18, 255}), 'g', 17) + F + (isDarkShade(*c) ? u"1"_s : u"0"_s);
            for (const int opacity : {0, 33, 50, 100})
                out += F + colorName(over(*c, opacity, Rgba{18, 52, 86, 255}));
        }
        return out;
    }
    return u"?"_s;
}

} // namespace

int main()
{
    std::string line;
    while (std::getline(std::cin, line)) {
        const auto space = line.find(' ');
        const QString mode = QString::fromStdString(line.substr(0, space));
        const QByteArray input = QByteArray::fromHex(QByteArray::fromStdString(line.substr(space + 1)));
        std::cout << answer(mode, input).toUtf8().toHex().constData() << '\n';
    }
    return 0;
}
