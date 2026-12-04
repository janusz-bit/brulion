// The C++ query parser and full-text index for the Rust port's differential test
// (tests/oracle/generate.py). Build inside `nix develop` from the repository root, after
// build-clang holds brulion_core_index (B = that build folder):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core rust/crates/brulion-index/tests/oracle/oracle.cpp \
//       $B/src/core/index/libbrulion_core_index.a $B/src/core/canvas/libbrulion_core_canvas.a \
//       $B/src/core/markdown/libbrulion_core_markdown.a $B/src/core/dates/libbrulion_core_dates.a \
//       $B/src/core/text/libbrulion_core_text.a $B/src/core/util/libbrulion_core_util.a \
//       -o oracle $(pkg-config --libs Qt6Core)
// Each stdin line is "<mode> <input as hex>"; each output line the hex of the answer's UTF-8
// (tests/qt_oracle.rs writes the same). Fields are joined by U+001F, records by U+001E, list items
// by U+001D. Offsets are UTF-8 byte offsets.
#include "index/indexcache_p.h"
#include "index/query.h"
#include "index/searchindex.h"
#include "index/vaultindex_p.h"
#include "markdown/parse.h"

#include <QByteArray>
#include <QStringDecoder>
#include <QStringList>

#include <cstdio>
#include <iostream>
#include <string>

using namespace brulion;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);
const QChar L(0x1d);

QString n(qint64 v)
{
    return QString::number(v);
}
QString b(bool v)
{
    return v ? u"1"_s : u"0"_s;
}
/// A UTF-16 offset of `s` as a UTF-8 byte offset.
qint64 bytes(const QString &s, qsizetype at)
{
    return s.first(at).toUtf8().size();
}

QString queryText(const Query &q)
{
    QStringList out{n(int(q.type)), b(q.explicitType), n(int(q.group)), q.groupProperty, q.groupPropertyName,
                    n(q.limit ? *q.limit : -1), n(int(q.view))};
    for (const QueryFilter &f : q.filters) {
        QStringList statuses, priorities, dates, conditions;
        for (TaskStatus s : f.statuses)
            statuses.append(n(int(s)));
        for (Priority p : f.priorities)
            priorities.append(n(int(p)));
        for (const QueryDateCondition &d : f.dates)
            dates.append(n(int(d.op)) + u'=' + d.expr);
        for (const QueryPropertyCondition &c : f.conditions)
            conditions.append(n(int(c.op)) + u'=' + c.value + u'=' + c.to + u'=' + b(c.quoted));
        out.append(u"F"_s + n(int(f.kind)) + u' ' + b(f.negate) + u' ' + f.values.join(L) + u' ' + statuses.join(L)
                   + u' ' + priorities.join(L) + u' ' + n(int(f.field)) + u' ' + dates.join(L) + u' ' + f.property
                   + u' ' + f.propertyName + u' ' + conditions.join(L));
    }
    for (const QuerySort &s : q.sort)
        out.append(u"S"_s + n(int(s.key)) + u' ' + b(s.descending) + u' ' + s.property + u' ' + s.name);
    for (const QueryColumn &c : q.columns)
        out.append(u"C"_s + n(int(c.kind)) + L + c.name + L + c.property + L + c.formula + L + c.label);
    for (const QuerySummary &s : q.summaries)
        out.append(u"M"_s + s.column + L + s.function);
    return out.join(F);
}

QString hitsText(const QList<SearchIndex::Hit> &hits)
{
    QStringList out;
    for (const SearchIndex::Hit &h : hits) {
        char score[64];
        std::snprintf(score, sizeof score, "%.17g", h.score);
        out.append(h.id + L + QString::fromLatin1(score) + L + h.terms.join(u'|') + L + n(h.literal));
    }
    return out.join(F);
}

QString answer(const QString &mode, const QString &input)
{
    if (mode == u"parse") {
        const auto r = parseQuery(input);
        if (const QString *e = std::get_if<QString>(&r))
            return u"E"_s + *e;
        return u"Q"_s + queryText(std::get<Query>(r));
    }
    if (mode == u"keys") {
        QStringList out;
        for (const QueryKeyToken &k : queryKeyTokens(input))
            out.append(k.key + L + n(bytes(input, k.from)) + L + n(bytes(input, k.to)) + L
                       + n(bytes(input, k.valueFrom)) + L + b(k.negated));
        return out.join(F) + R + queryPropertyKey(input) + R + querySummaryFunction(input);
    }
    if (mode == u"names") {
        // content F edit values (L-joined): name i gets value i % count (none: no edits).
        const QStringList parts = input.split(F);
        const QString &content = parts.at(0);
        const QStringList values = parts.size() > 1 && !parts.at(1).isEmpty() ? parts.at(1).split(L) : QStringList();
        const QList<QueryNameRef> names = findQueryNames(content);
        QStringList out;
        QList<QueryNameEdit> edits;
        for (qsizetype i = 0; i < names.size(); ++i) {
            const QueryNameRef &r = names[i];
            const QString value = values.isEmpty() ? QString() : values.at(i % values.size());
            out.append(n(int(r.kind)) + L + r.value + L + n(bytes(content, r.from)) + L + n(bytes(content, r.to)) + L
                       + b(r.bracketed) + L + (r.quote.isNull() ? QString() : QString(r.quote)) + L
                       + formatQueryName(r, value));
            if (!values.isEmpty())
                edits.append({r.from, r.to, value});
        }
        int applied = 0;
        const QString after = retargetQueryNames(content, edits, &applied);
        const ParsedNote note = markdown::parseNote(u"a.md"_s, content);
        return out.join(F) + R + b(index_detail::hasQueryBlocks(content, note)) + R + n(applied) + R + after;
    }
    if (mode == u"search") {
        // Records: S id title aliases content | X id (remove) | Q query limit | E (encoded) | T text
        // (tokenize) | Z (squeeze) | D (decode the encoded index and go on with it).
        SearchIndex s;
        QStringList out;
        for (const QString &record : input.split(R)) {
            const QStringList f = record.split(F);
            const QString &op = f.at(0);
            QString line;
            if (op == u"S") {
                s.set(f.at(1), f.at(2), f.at(3).isEmpty() ? QStringList() : f.at(3).split(L), f.at(4));
                continue;
            } else if (op == u"X") {
                s.remove(f.at(1));
                continue;
            } else if (op == u"Z") {
                s.squeeze();
                continue;
            } else if (op == u"Q") {
                line = hitsText(s.search(f.at(1), f.at(2).toInt()));
            } else if (op == u"E") {
                line = QString::fromLatin1(indexcache::detail::encodeSearch(s).toHex());
            } else if (op == u"T") {
                line = SearchIndex::tokenize(f.at(1)).join(L);
            } else if (op == u"D") {
                std::optional<SearchIndex> d = indexcache::detail::decodeSearch(indexcache::detail::encodeSearch(s));
                line = d ? u"ok"_s : u"fail"_s;
                if (d)
                    s = std::move(*d);
            }
            out.append(line + u' ' + n(s.size()) + u' ' + n(s.termCount()));
        }
        return out.join(R);
    }
    if (mode == u"decode") {
        // Hex bytes of a (possibly broken) search section.
        const std::optional<SearchIndex> d = indexcache::detail::decodeSearch(QByteArray::fromHex(input.toLatin1()));
        if (!d)
            return u"fail"_s;
        return QString::fromLatin1(indexcache::detail::encodeSearch(*d).toHex()) + R + n(d->size());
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
        // (Not QString::fromUtf8(): it drops a leading byte order mark, which a note may start with.)
        QStringDecoder decode(QStringConverter::Utf8, QStringConverter::Flag::ConvertInitialBom);
        const QString input = decode(QByteArray::fromHex(QByteArray::fromStdString(line.substr(space + 1))));
        std::cout << answer(mode, input).toUtf8().toHex().toStdString() << '\n';
    }
}
