// The C++ log module for the Rust port's differential test (tests/oracle/generate.py). Build
// (inside `nix develop`, after `scripts/dev-build.sh brulion_core_log` made build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core oracle.cpp build-clang/src/core/log/libbrulion_core_log.a \
//       -o oracle $(pkg-config --libs Qt6Core)
// Run with TZ=Europe/Warsaw. Each stdin line is "<mode> <input as hex>" (fields of the input
// joined by U+001F); each output line the hex of the answer's UTF-8: fields joined by U+001F,
// records by U+001E (tests/qt_oracle.rs writes the same).
#include "log/categories.h"
#include "log/entry.h"
#include "log/redact.h"
#include "log/slowscope.h"

#include <QByteArray>
#include <QDateTime>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion::logging;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString n(qint64 v) { return QString::number(v); }

QString entryText(const Entry &e)
{
    return QStringList{n(qint64(e.seq)), n(e.time), QString(levelLetter(e.level)), e.category, e.message, n(e.repeat),
                       n(e.lastTime)}
            .join(F);
}

QString answer(const QString &mode, const QString &input)
{
    const QStringList f = input.split(F);
    if (mode == u"lines") {
        // parseLines, then every entry written back.
        QString out = u"lines"_s;
        for (const Entry &e : parseLines(input))
            out += R + entryText(e) + F + formatLine(e);
        return out;
    }
    if (mode == u"format") {
        // time, level letter, category, message, repeat, lastTime
        Entry e;
        e.time = f.value(0).toLongLong();
        e.level = levelFromLetter(f.value(1).isEmpty() ? QChar(u'I') : f.value(1).at(0)).value_or(Level::Info);
        e.category = f.value(2);
        e.message = f.value(3);
        e.repeat = f.value(4).toInt();
        e.lastTime = f.value(5).toLongLong();
        return formatLine(e) + R + formatRepeatLine(e);
    }
    if (mode == u"time") {
        // As entry.cpp's parseTime, then formatTime of the instant and of the number.
        QString out;
        if (input.size() == 23) {
            const QDateTime t = QDateTime::fromString(input, u"yyyy-MM-dd HH:mm:ss.zzz"_s);
            if (t.isValid())
                out = n(t.toMSecsSinceEpoch()) + F + formatTime(t.toMSecsSinceEpoch());
        }
        return out;
    }
    if (mode == u"ms")
        return formatTime(input.toLongLong());
    if (mode == u"redact")
        return redact(input);
    if (mode == u"redact-repeat") // unit, count, tail
        return redact(f.value(0).repeated(f.value(1).toInt()) + f.value(2));
    if (mode == u"secrets") {
        // The secrets, then the text.
        clearSecrets();
        for (qsizetype i = 0; i + 1 < f.size(); ++i)
            addSecret(f.at(i));
        const QString out = n(secretCount()) + F + redact(f.last());
        clearSecrets();
        return out;
    }
    if (mode == u"size") {
        const qint64 v = input.toLongLong();
        return formatBytes(v) + F + formatMs(v);
    }
    if (mode == u"group")
        return categoryGroup(input);
    if (mode == u"truncate") // unit, count, tail: the unit repeated, then the tail
        return truncateMessage(f.value(0).repeated(f.value(1).toInt()) + f.value(2));
    if (mode == u"level") {
        const auto l = levelFromName(input);
        return l ? levelName(*l) : u"-"_s;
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
        std::cout << answer(mode, QString::fromUtf8(input)).toUtf8().toHex().constData() << '\n';
    }
    return 0;
}
