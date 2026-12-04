// The C++ editor helpers for the Rust port's differential test (tests/oracle/helpers.py): input
// rules (inputrules.h), block moves (blockmove.h) and stopTaskClocksIn (taskhelpers.h). Build from
// the root of a checkout whose build-clang has the editor's libraries (inside `nix develop`):
//   L=build-clang/src
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core Qt6Gui) -I src/core -I src/app/editor \
//       rust/crates/brulion-app-editor/tests/oracle/helpers.cpp \
//       -Wl,--start-group $L/app/editor/libbrulion_editor_model.a $L/app/editor/libbrulion_editorhost.a \
//       $L/core/*/libbrulion_core_*.a -Wl,--end-group -o helpers-oracle \
//       $(pkg-config --libs Qt6Core Qt6Gui Qt6Network)
// Run with TZ=UTC. Each stdin line is "<mode> <input as hex>" (fields of the input joined by the
// byte 0x1f); each output line the hex of the answer's UTF-8: fields joined by U+001F. Positions
// are UTF-16 units (the generator adds their byte offsets).
//   rules  text, cursor, typed, rules ("match\x1dreplace\x1dword" joined by \x1e) →
//          inputRuleMatch, inputRuleHit ("from,to,replace" or "-"), inputRuleProtected and
//          sourceInputRuleProtected at every position 0…size ("0"/"1", "x" inside a surrogate pair)
//   move   content, first, last, gap, depth → planBlockMove's steps ("UDIO" letters, "-": none),
//          the text after applying them, placeTarget without and with rows [first, last + 1)
//          moved ("parentRow,beforeRow", -1 for uid 0; "-": none)
//   stop   content, now ("yyyy-MM-dd HH:mm:ss"), keepLine → stopTaskClocksIn
#include "blockmove.h"
#include "inputrules.h"
#include "markdown/blockdocument.h"
#include "taskhelpers.h"

#include <QByteArray>
#include <QDateTime>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::editor;
using namespace Qt::StringLiterals;
using markdown::BlockDocument;

namespace {

const QChar F(0x1f);

QString hitText(const std::optional<InputRuleHit> &h)
{
    return h ? QString::number(h->from) + u',' + QString::number(h->to) + u',' + h->replace : u"-"_s;
}

QString positions(const QString &text, bool source)
{
    QString out;
    for (int at = 0; at <= text.size(); ++at) {
        if (at > 0 && at < text.size() && text[at].isLowSurrogate() && text[at - 1].isHighSurrogate()) {
            out += u'x';
            continue;
        }
        out += (source ? sourceInputRuleProtected(text, at) : inputRuleProtected(text, at)) ? u'1' : u'0';
    }
    return out;
}

QString rules(const QStringList &f)
{
    const QString text = f.value(0);
    const int cursor = f.value(1).toInt();
    const int typed = f.value(2).toInt();
    QList<InputRule> list;
    for (const QString &r : f.value(3).split(QChar(0x1e), Qt::SkipEmptyParts)) {
        const QStringList parts = r.split(QChar(0x1d));
        list.append(InputRule{parts.value(0), parts.value(1), parts.value(2) == u"1"_s});
    }
    return QStringList{hitText(inputRuleMatch(text, cursor, typed, list)),
                       hitText(inputRuleHit(text, cursor, typed, list)), positions(text, false),
                       positions(text, true)}
            .join(F);
}

QString rowOf(const BlockDocument &doc, quint64 uid) { return QString::number(uid ? doc.indexOfUid(uid) : -1); }

QString targetText(const BlockDocument &doc, const std::optional<PlaceTarget> &t)
{
    return t ? rowOf(doc, t->parent) + u',' + rowOf(doc, t->before) : u"-"_s;
}

QString move(const QStringList &f)
{
    BlockDocument doc(f.value(0));
    const int first = f.value(1).toInt();
    const int last = f.value(2).toInt();
    const BlockPlace place{f.value(3).toInt(), f.value(4).toInt()};
    const QString without = targetText(doc, placeTarget(doc, place));
    const QString with = targetText(doc, placeTarget(doc, place, first, last + 1));
    const std::optional<QList<MoveStep>> steps = planBlockMove(doc, first, last, place);
    QString letters = u"-"_s;
    QString after;
    if (steps) {
        letters.clear();
        const QList<int> tops = doc.rangeTops(first, last);
        const quint64 a = doc.at(tops.first()).uid;
        const quint64 b = doc.at(tops.last()).uid;
        for (MoveStep s : *steps) {
            letters += QStringLiteral("UDIO")[int(s)];
            if (!applyMoveStep(doc, a, b, s).changed())
                letters += u'!';
        }
        after = doc.toString();
    }
    return QStringList{letters, after, without, with}.join(F);
}

QString stop(const QStringList &f)
{
    const QDateTime now = QDateTime::fromString(f.value(1), u"yyyy-MM-dd HH:mm:ss"_s);
    return stopTaskClocksIn(f.value(0), now, f.value(2).toInt());
}

} // namespace

int main()
{
    std::string line;
    while (std::getline(std::cin, line)) {
        const auto space = line.find(' ');
        const std::string mode = line.substr(0, space);
        const QString input = QString::fromUtf8(QByteArray::fromHex(QByteArray::fromStdString(line.substr(space + 1))));
        const QStringList f = input.split(F);
        QString answer;
        if (mode == "rules")
            answer = rules(f);
        else if (mode == "move")
            answer = move(f);
        else if (mode == "stop")
            answer = stop(f);
        std::cout << answer.toUtf8().toHex().toStdString() << '\n';
    }
    return 0;
}
