// The C++ webpicture module for the Rust port's differential test (tests/oracle/generate.py). Build
// (inside `nix develop`, after `scripts/dev-build.sh brulion_core_webpicture` made build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core Qt6Network) -I src/core oracle.cpp \
//       build-clang/src/core/webpicture/libbrulion_core_webpicture.a build-clang/src/core/util/libbrulion_core_util.a \
//       -o oracle $(pkg-config --libs Qt6Core Qt6Network)
// Each stdin line is "<mode> <input as hex>" (fields joined by U+001F); each output line the hex
// of the answer's UTF-8: fields joined by U+001F, records by U+001E (tests/qt_oracle.rs writes the
// same).
#include "webpicture/picturecache.h"
#include "webpicture/webpicture.h"

#include <QByteArray>
#include <QStringList>
#include <QUrl>

#include <iostream>
#include <string>

using namespace brulion::webpicture;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString b(bool v) { return v ? u"1"_s : u"0"_s; }

QString urlText(const QUrl &u)
{
    if (!u.isValid())
        return u"invalid"_s;
    return QStringList{u.scheme(), u.host(), QString::number(u.port()), u.path(QUrl::FullyDecoded),
                       QString::fromUtf8(u.toEncoded()), PictureCache::keyOf(u), displayName(u),
                       attachmentName(u, u"png"_s), attachmentName(u, u"jpg"_s), b(isPrivateHost(u.host()))}
            .join(F);
}

QString answer(const QString &mode, const QByteArray &bytes)
{
    const QString input = QString::fromUtf8(bytes);
    const QStringList f = input.split(F);
    if (mode == u"web") {
        const QUrl u = webUrl(input);
        return b(isWebUrl(input)) + R + urlText(u);
    }
    if (mode == u"url") { // QUrl(text) as the tests and the fetcher's redirects make them
        const QUrl u(input);
        return b(u.isValid()) + F + u.scheme() + F + u.host() + F + b(u.host().isEmpty()) + R
               + (u.isValid() ? urlText(u) : u"-"_s);
    }
    if (mode == u"host")
        return b(isPrivateHost(input));
    if (mode == u"redirect") {
        const QUrl from(f.value(0)), to(f.value(1));
        return b(redirectAllowed(from, to)) + F + b(redirectAllowed(from, to, [](const QString &) { return false; }))
               + F + to.toDisplayString();
    }
    if (mode == u"sniff")
        return sniffFormat(bytes);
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
