// The C++ codethreads module for the Rust port's differential test (tests/oracle/generate.py).
// Build (inside `nix develop`, from the repository's root, after `scripts/dev-build.sh
// tst_codethreads` made build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core oracle.cpp -Wl,--start-group build-clang/src/core/*/*.a \
//       build-clang/3rdparty/bearssl/*.a -Wl,--end-group -o oracle $(pkg-config --libs Qt6Core Qt6Network)
// Run with TZ=UTC. Each stdin line is "<mode> <input as hex>" (fields of the input joined by
// U+001F); each output line the hex of the answer's UTF-8 (a lone surrogate as U+FFFD, as a facade
// converts it).
#include "codethreads/codethreads.h"

#include <QByteArray>
#include <QStringDecoder>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::codethreads;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);

QString b(bool v) { return v ? u"1"_s : u"0"_s; }
QString t(const QDateTime &d) { return d.isValid() ? formatTime(d) : u"-"_s; }
QDateTime at(const QString &s) { return s.isEmpty() ? QDateTime() : parseTime(s); }

QString answer(const QString &mode, const QString &input)
{
    const QStringList f = input.split(F);
    const auto field = [&](int i) { return f.value(i); };
    if (mode == u"state") {
        const State s = readState(input);
        return t(s.settled) + F + t(s.snoozedUntil) + F + b(s.neverAutoSettle);
    }
    if (mode == u"edit") { // content, time
        const QString c = field(0);
        const QDateTime when = at(field(1));
        return QStringList{settle(c, when), unsettle(c), snooze(c, when), wake(c), setNeverAutoSettle(c, true),
                           setNeverAutoSettle(c, false), reactivated(c)}
                .join(F);
    }
    if (mode == u"section") { // settled, snoozed, pinned, archived, needsUser, now
        State s;
        s.settled = at(field(0));
        s.snoozedUntil = at(field(1));
        return sectionName(sectionOf(s, {field(2) == u"1", field(3) == u"1", field(4) == u"1"}, at(field(5))));
    }
    if (mode == u"snooze") { // preset, now
        const auto end = snoozeEnd(field(0), at(field(1)));
        return end ? t(*end) : u"none"_s;
    }
    if (mode == u"rules") { // settled, never, archived, last, now, days, busy, pr, cleanup, changes, others, running
        State s;
        s.settled = at(field(0));
        s.neverAutoSettle = field(1) == u"1";
        Facts facts;
        facts.archived = field(2) == u"1";
        const QDateTime now = at(field(4));
        const int days = field(5).toInt();
        const bool busy = field(6) == u"1";
        const PullRequest pr = pullRequestOf(field(7));
        const Cleanup cleanup = cleanupOf(field(8));
        const int changes = field(9).toInt();
        return QStringList{b(settlesFromInactivity(s, facts, at(field(3)), now, days, busy)),
                           b(settlesFromPullRequest(s, facts, pr, busy)), QString::number(int(pr)),
                           QString::number(int(cleanup.when)) + u':' + QString::number(cleanup.days),
                           b(removesWorktree(s, pr, cleanup, now, changes, field(10) == u"1")),
                           b(removesIdleWorktree(at(field(3)), days, now, changes, field(11) == u"1"))}
                .join(F);
    }
    if (mode == u"time")
        return t(parseTime(input));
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
