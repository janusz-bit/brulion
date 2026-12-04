// The C++ comments module for the Rust port's differential test (tests/oracle/generate.py). Build
// (inside `nix develop`, after `scripts/dev-build.sh brulion_core_comments` made build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core rust/crates/brulion-comments/tests/oracle/oracle.cpp \
//       -Wl,--start-group build-clang/src/core/*/libbrulion_core_*.a -Wl,--end-group \
//       -o oracle $(pkg-config --libs Qt6Core)
// Run with TZ=UTC. Each stdin line is "<mode> <input as hex>" (fields of the input joined by
// U+001F, records by U+001E); each output line the hex of the answer's UTF-8 (tests/qt_oracle.rs
// writes the same).
//   parse    id, text                       -> "0", or "1" and the comment's fields
//   ser      note, block, author, created (ISO text), reply-to, resolved (0|1), text, previous
//                                           -> serializeComment()
//   id       "yyyy-MM-dd HH:mm:ss", author, random -> newCommentId()
//   threads  records of id, created (ISO text), reply-to -> threadsOf(): threads "|"-separated,
//            each "first:reply,reply"
#include "comments/comments.h"

#include <QByteArray>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion::comments;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString timeText(const QDateTime &t)
{
    if (!t.isValid())
        return u"-"_s;
    const QString zone = t.timeSpec() == Qt::LocalTime ? u"L"_s
                         : t.timeSpec() == Qt::UTC     ? u"U"_s
                                                       : u"O"_s + QString::number(t.offsetFromUtc());
    return t.toString(u"yyyy-MM-ddTHH:mm:ss.zzz"_s) + u' ' + zone;
}

QString answer(const QString &mode, const QString &input)
{
    const QStringList f = input.split(F);
    const auto at = [&](qsizetype i) { return f.value(i); };
    if (mode == u"parse") {
        const std::optional<Comment> c = parseComment(at(0), at(1));
        if (!c)
            return u"0"_s;
        return QStringList{u"1"_s, c->id, c->note, c->block, c->author, timeText(c->created), c->replyTo,
                           c->resolved ? u"1"_s : u"0"_s, c->text}
                .join(F);
    }
    if (mode == u"ser") {
        Comment c;
        c.id = u"x"_s;
        c.note = at(0);
        c.block = at(1);
        c.author = at(2);
        c.created = QDateTime::fromString(at(3), Qt::ISODate);
        c.replyTo = at(4);
        c.resolved = at(5) == u"1";
        c.text = at(6);
        return serializeComment(c, at(7));
    }
    if (mode == u"id")
        return newCommentId(QDateTime::fromString(at(0), u"yyyy-MM-dd HH:mm:ss"_s), at(1), at(2).toUInt());
    if (mode == u"threads") {
        QList<Comment> list;
        for (const QString &record : input.split(R)) {
            const QStringList r = record.split(F);
            Comment c;
            c.id = r.value(0);
            c.created = QDateTime::fromString(r.value(1), Qt::ISODate);
            c.replyTo = r.value(2);
            list.append(c);
        }
        QStringList out;
        for (const Thread &t : threadsOf(list)) {
            QStringList replies;
            for (const Comment &c : t.replies)
                replies.append(c.id);
            out.append(t.first.id + u':' + replies.join(u','));
        }
        return out.join(u'|');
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
