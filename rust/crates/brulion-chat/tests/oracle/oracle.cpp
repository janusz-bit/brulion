// The C++ chat module for the Rust port's differential test (tests/oracle/generate.py). Build
// (inside `nix develop`, after `scripts/dev-build.sh brulion_core_chat` made build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core oracle.cpp build-clang/src/core/chat/libbrulion_core_chat.a \
//       build-clang/src/core/util/libbrulion_core_util.a -o oracle $(pkg-config --libs Qt6Core)
// Run with TZ=UTC. Each stdin line is "<mode> <input as hex>" (fields of the input joined by
// U+001F); each output line the hex of the answer's UTF-8: fields joined by U+001F, records by
// U+001E (tests/qt_oracle.rs writes the same).
#include "chat/chat.h"

#include <QByteArray>
#include <QStringList>
#include <QVariantMap>

#include <iostream>
#include <string>

using namespace brulion::chat;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString n(qint64 v) { return QString::number(v); }
QString b(bool v) { return v ? u"1"_s : u"0"_s; }

QDateTime timeOf(const QString &text)
{
    return text.isEmpty() ? QDateTime() : QDateTime::fromString(text, u"yyyy-MM-dd HH:mm"_s);
}

QString timeText(const QDateTime &t) { return t.isValid() ? t.toString(u"yyyy-MM-dd HH:mm"_s) : u"-"_s; }

QString conversationText(const Conversation &c)
{
    QString out = QStringList{c.page, c.partner, c.fork, c.parent, b(c.pinned), b(c.archived), c.side, n(c.sideFrom),
                              c.project, c.worktree, c.branch, c.computer}
                          .join(F);
    for (const Message &m : c.messages)
        out += R + QStringList{m.role == Role::User ? u"U"_s : u"A"_s, m.text, n(m.line), n(m.endLine), timeText(m.time),
                               m.pictures.join(u'|'), n(int(m.flag)), m.from, n(cost(m))}
                           .join(F);
    return out;
}

QString historyText(const QVariantList &h)
{
    QString out;
    for (const QVariant &v : h) {
        const QVariantMap m = v.toMap();
        out += R + m.value(u"role"_s).toString() + F + m.value(u"content"_s).toString() + F
               + m.value(u"images"_s).toStringList().join(u'|') + F + b(m.contains(u"images"_s));
    }
    return out;
}

QString answer(const QString &mode, const QString &input)
{
    const QStringList f = input.split(F);
    const auto at = [&](int i) { return f.value(i); };
    if (mode == u"parse") {
        const Conversation c = parse(input);
        return conversationText(c) + R + u"prompts"_s + F + prompts(c).join(F) + R + u"first"_s + F
               + n(firstSent(c, 30)) + F + n(firstSent(c, 3000)) + R + u"history"_s + historyText(history(c))
               + R + u"nopic"_s + historyText(history(c, 1, false));
    }
    if (mode == u"append")
        return appendMessage(at(0), at(1) == u"U" ? Role::User : Role::Assistant, at(2), timeOf(at(3)), at(4));
    if (mode == u"format")
        return formatMessage(at(0) == u"U" ? Role::User : Role::Assistant, at(1), at(2), timeOf(at(3)), at(4));
    if (mode == u"new")
        return newConversation(at(0), at(1), at(2), timeOf(at(3)), at(4), at(5));
    if (mode == u"field")
        return setField(at(0), at(1), at(2));
    if (mode == u"fm")
        return setFrontmatterValue(at(0), at(1), at(2));
    if (mode == u"flag")
        return setFlag(at(0), at(1).toInt(), Flag(at(2).toInt()), at(3));
    if (mode == u"mark")
        return setMark(at(0), at(1) == u"P" ? Mark::Pinned : Mark::Archived, at(2) == u"1", at(3));
    if (mode == u"pictures")
        return picturesIn(input).join(F) + R + withoutPictures(input) + R + quoted(input) + R + wakeSource(input) + R
               + preview(input, 20) + R + preview(input) + R + splitTitle(input).first + F + splitTitle(input).second;
    if (mode == u"title")
        return pageTitle(at(0), QDate(2026, 11, 15), at(1));
    if (mode == u"cut") // content, index, source
        return truncated(at(0), at(1).toInt()) + R + forked(at(0), at(1).toInt(), at(2));
    if (mode == u"side")
        return sideChat(at(0), at(1), at(2), timeOf(at(3)), at(4));
    if (mode == u"wake")
        return wakeMessage(Wake(at(0).toInt()), at(1), at(2), at(3), WakeHeld(at(4).toInt()), at(5).toInt());
    if (mode == u"with")
        return withPictures(at(0), f.mid(1));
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
