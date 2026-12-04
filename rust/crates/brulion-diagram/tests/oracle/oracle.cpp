// The C++ diagram module for the Rust port's differential test (tests/oracle/generate.py). Build:
//   clang++ -std=c++20 -O2 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_USE_QSTRINGBUILDER -DQT_NO_KEYWORDS \
//       $(pkg-config --cflags Qt6Core) -I src/core oracle.cpp src/core/diagram/*.cpp -o oracle $(pkg-config --libs Qt6Core)
// Each stdin line is a source in
// hex; each output line is the hex of "<kind> <error code or -1> <line>\n<type>\n<detail>\n<svg>".
#include "diagram/diagram.h"
#include "diagram/svg.h"
#include <QByteArray>
#include <iostream>
#include <string>
using namespace brulion::diagram;
int main()
{
    const Palette light = lightPalette();
    const Palette dark = darkPalette();
    std::string line;
    while (std::getline(std::cin, line)) {
        const QString source = QString::fromUtf8(QByteArray::fromHex(QByteArray::fromStdString(line)));
        const Result r = render(source);
        QString out = QString::number(int(r.kind)) + QLatin1Char(0x20) + QString::number(r.error ? int(r.error->code) : -1) + QLatin1Char(0x20)
                      + QString::number(r.error ? r.error->line : 0) + u'\n' + r.typeName + u'\n'
                      + (r.error ? r.error->detail : QString()) + u'\n';
        if (r.ok())
            out += toSvg(r.scene, light, &dark);
        std::cout << out.toUtf8().toHex().toStdString() << "\n";
    }
    return 0;
}
