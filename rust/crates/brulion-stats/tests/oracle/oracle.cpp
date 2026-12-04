// The C++ stats module for the Rust port's differential test (tests/oracle/generate.py). Build
// (inside `nix develop`, from the repository's root, after `scripts/dev-build.sh tst_stats` made
// build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core oracle.cpp -Wl,--start-group build-clang/src/core/*/*.a \
//       build-clang/3rdparty/bearssl/*.a -Wl,--end-group -o oracle $(pkg-config --libs Qt6Core Qt6Network)
// Each stdin line is "<mode> <input as hex>" (fields of the input joined by U+001F); each output
// line the hex of the answer's UTF-8 (a lone surrogate as U+FFFD, as a facade converts it).
#include "stats/textstats.h"

#include <QByteArray>
#include <QStringDecoder>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::stats;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);

QString n(qint64 v) { return QString::number(v); }

QString statsText(const TextStats &s)
{
    return n(s.words) + u',' + n(s.characters) + u',' + n(s.charactersNoSpaces) + u',' + n(s.readingMinutes);
}

QString answer(const QString &mode, const QString &input)
{
    const QStringList f = input.split(F);
    if (mode == u"md") {
        CountOptions options;
        options.page = f.value(1) == u"1";
        return readableText(f.value(0), options) + F + statsText(countMarkdown(f.value(0), options));
    }
    if (mode == u"plain")
        return statsText(countPlainText(input)) + F + n(countWords(input));
    return u"?"_s;
}

/// A lone surrogate as U+FFFD (what `String::from_utf16_lossy` gives at the bridge).
QByteArray lossyUtf8(const QString &s)
{
    QString out;
    out.reserve(s.size());
    for (qsizetype i = 0; i < s.size(); ++i) {
        const QChar c = s[i];
        if (c.isHighSurrogate() && i + 1 < s.size() && s[i + 1].isLowSurrogate()) {
            out += c;
            out += s[++i];
        } else if (c.isSurrogate()) {
            out += QChar(0xfffd);
        } else {
            out += c;
        }
    }
    return out.toUtf8();
}

} // namespace

int main()
{
    std::string line;
    while (std::getline(std::cin, line)) {
        const auto space = line.find(' ');
        const QString mode = QString::fromStdString(line.substr(0, space));
        const QByteArray input = QByteArray::fromHex(QByteArray::fromStdString(line.substr(space + 1)));
        // (A leading U+FEFF is the input's: QString::fromUtf8() would drop it.)
        QStringDecoder decoder(QStringDecoder::Utf8, QStringDecoder::Flag::ConvertInitialBom);
        const QString text = decoder(input);
        std::cout << lossyUtf8(answer(mode, text)).toHex().constData() << '\n' << std::flush;
    }
    return 0;
}
