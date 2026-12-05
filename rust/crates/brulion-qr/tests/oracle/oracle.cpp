// The C++ qr module for the Rust port's differential test (tests/oracle/generate.py). Build (inside
// `nix develop`, from the repository's root, after `scripts/dev-build.sh tst_qr` made build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core oracle.cpp -Wl,--start-group build-clang/src/core/*/*.a \
//       build-clang/3rdparty/bearssl/*.a build-clang/3rdparty/qrcodegen/*.a -Wl,--end-group -o oracle \
//       $(pkg-config --libs Qt6Core Qt6Network)
// Each stdin line is "<mode> <input as hex>" (fields of the input joined by U+001F); each output
// line the hex of the answer's UTF-8 (a lone surrogate as U+FFFD, as a facade converts it).
#include "qr/qrcode.h"
#include "qr/qrtext.h"

#include <QByteArray>
#include <QStringDecoder>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::qr;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString n(qint64 v) { return QString::number(v); }

QString codeText(const Code &c)
{
    QString bits;
    bits.reserve(c.modules.size());
    for (const bool m : c.modules)
        bits += m ? u'1' : u'0';
    return n(c.version) + F + n(c.size) + F + n(int(c.ecc)) + F + n(c.mask) + F + bits;
}

QString answer(const QString &mode, const QString &input)
{
    const QStringList f = input.split(F);
    const auto at = [&](int i) { return f.value(i); };
    if (mode == u"enc")
        return codeText(encode(input));
    if (mode == u"bytes")
        return codeText(encodeBytes(QByteArray::fromHex(input.toLatin1())));
    if (mode == u"note") {
        NoteTextOptions options;
        options.format = at(1) == u"1" ? TextFormat::PlainText : TextFormat::Markdown;
        options.title = at(2);
        options.blockText = [](const QString &id) { return id == u"abc123"_s ? u"tekst bloku"_s : QString(); };
        return noteText(at(0), options) + F + (hasOwnTitle(at(0)) ? u"1"_s : u"0"_s);
    }
    if (mode == u"split")
        return splitText(at(0), at(1).toLongLong()).join(R);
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
