// Qt's QXmlStreamReader/QXmlStreamWriter as the C++ drawing module uses them, for the Rust port's
// differential test of `xml.rs` (tests/oracle/generate_xml.py writes tests/qt_oracle_xml.txt).
// Build (inside `nix develop`, after `scripts/dev-build.sh brulion_core_drawing` made build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core xml.cpp build-clang/src/core/drawing/libbrulion_core_drawing.a \
//       build-clang/3rdparty/miniz/libbrulion_miniz.a build-clang/src/core/util/libbrulion_core_util.a \
//       -o xml-oracle $(pkg-config --libs Qt6Core)
// Each stdin line is "<mode> <input as hex>"; each output line the hex of the answer:
//   dark   input: bytes; answer: "-" for none, else "+" and darkSvg's bytes
//   tag    input: UTF-16LE text; answer: "-", else the name, the offset and the attributes
//          (qualified name and value), strings as hex UTF-16 units, fields joined by U+001F,
//          attributes by U+001E — a copy of svgwrite.cpp's firstStartTag
//   scene  input: picture bytes; answer: "-", else "+" and svgWithScene(picture, a small scene)
#include "drawing/palette.h"
#include "drawing/svgwrite.h"

#include <QByteArray>
#include <QString>
#include <QXmlStreamReader>

#include <iostream>
#include <string>

using namespace brulion::drawing;
using namespace Qt::StringLiterals;

namespace {

QByteArray hexUnits(QStringView s)
{
    QByteArray out;
    for (const QChar c : s)
        out += QByteArray::number(c.unicode(), 16).rightJustified(4, '0');
    return out;
}

/// svgwrite.cpp's firstStartTag (in an anonymous namespace there).
QByteArray firstStartTag(QStringView text)
{
    QXmlStreamReader xml(text);
    while (!xml.atEnd()) {
        if (xml.readNext() == QXmlStreamReader::StartElement) {
            QByteArray out = hexUnits(xml.name()) + '\x1f' + QByteArray::number(xml.characterOffset());
            for (const QXmlStreamAttribute &a : xml.attributes())
                out += '\x1e' + hexUnits(a.qualifiedName()) + '\x1f' + hexUnits(a.value());
            return out;
        }
    }
    return "-";
}

QByteArray answer(const std::string &mode, const QByteArray &input)
{
    if (mode == "dark") {
        const std::optional<QByteArray> dark = darkSvg(input);
        return dark ? '+' + *dark : QByteArray("-");
    }
    if (mode == "tag") {
        QString text;
        for (qsizetype i = 0; i + 1 < input.size(); i += 2)
            text += QChar(char16_t(uchar(input[i]) | (uchar(input[i + 1]) << 8)));
        return firstStartTag(text);
    }
    if (mode == "scene") {
        std::optional<QByteArray> svg = svgWithScene(input, QByteArrayView(R"({"type":"excalidraw"})"));
        if (!svg)
            return "-";
        return '+' + *svg;
    }
    return "?";
}

} // namespace

int main()
{
    std::string line;
    while (std::getline(std::cin, line)) {
        const auto space = line.find(' ');
        const std::string mode = line.substr(0, space);
        const QByteArray input = QByteArray::fromHex(QByteArray::fromStdString(line.substr(space + 1)));
        std::cout << answer(mode, input).toHex().constData() << '\n';
    }
    return 0;
}
