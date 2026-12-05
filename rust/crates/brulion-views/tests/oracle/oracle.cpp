// The C++ views module for the Rust port's differential test (tests/oracle/generate.py,
// tests/qt_oracle.rs). Build with tests/oracle/build.sh (inside `nix develop`, against a build
// folder holding brulion_core_views). Run with TZ=Europe/Warsaw. Each stdin line is the hex of one
// session (records joined by U+001E, fields by U+001F); each output line the hex of the session's
// dump (one item per record that asks something, joined by U+001E):
//   N path content                                                   index.update
//   V current today now month weekStart steps limit folder source    parseQuery + runQuery +
//                                                                    buildQueryView, then the
//                                                                    view's edits (below)
//   B current today now month weekStart steps limit folder view yaml parseBase + runBase, edits
//   W O|S yaml view items                                            setBaseViewOrder / Sort
//   S function values                                                summarize
//   E content field key value type blockRow line ownEnd today        applyRowEdit
//   O source key value                                               setQueryOption
//   L items                                                          queryList
// Values: N null, s<text>, n<number>, b0 / b1, l<items joined by U+001D>. A view's edits: for the
// first rows, moveEdit to every group (applied to the row's note), dateEdit to two days of the
// month (applied), newPageContent and newTaskLines for every group, columnNames (queries).
// The stat of a path: size = UTF-8 bytes × 13, mtime = 1761440400000 + bytes × 1800000; none for
// paths starting with "x".
#include "views/bases.h"
#include "views/edits.h"
#include "views/view.h"

#include <QCoreApplication>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::views;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);
const QChar I(0x1d);
const QChar J(0x1c);

QString num(double n)
{
    return QString::number(n, 'g', 17);
}

QString enc(const QVariant &v)
{
    if (!v.isValid() || v.isNull())
        return u"N"_s;
    switch (v.typeId()) {
    case QMetaType::QString: return u"s"_s + v.toString();
    case QMetaType::Double: return u"n"_s + num(v.toDouble());
    case QMetaType::Bool: return v.toBool() ? u"b1"_s : u"b0"_s;
    case QMetaType::QStringList: return u"l"_s + v.toStringList().join(I);
    case QMetaType::LongLong:
    case QMetaType::Int: return u"i"_s + v.toString();
    default: return u"?"_s + QString::fromLatin1(v.typeName());
    }
}

QVariant dec(const QString &s)
{
    if (s.isEmpty() || s == u"N")
        return {};
    const QString rest = s.sliced(1);
    switch (s.at(0).unicode()) {
    case 's': return rest;
    case 'n': return rest.toDouble();
    case 'b': return rest == u"1";
    case 'l': return rest.isEmpty() ? QStringList() : rest.split(I);
    default: return {};
    }
}

QString date(QDate d)
{
    return d.isValid() ? d.toString(Qt::ISODate) : QString();
}

QString dumpView(const ViewResult &v)
{
    QStringList out;
    out.append(u"K"_s + viewKindName(v.kind) + F + QString::number(int(v.type)) + F + QString::number(v.total) + F
               + (v.limited ? u"1"_s : u"0"_s) + F + v.notice + F + v.groupKind + F + v.groupProperty + F
               + QString::number(v.groupColumn) + F + QString::number(v.dateColumn) + F + date(v.month));
    for (const Column &c : v.columns)
        out.append(u"C"_s + c.id + F + c.label + F + QString::number(int(c.kind)) + F + c.property + F + c.type + F
                   + (c.editable ? u"1"_s : u"0"_s) + F + c.summary + F + c.summaryLabel + F + c.summaryText + F
                   + c.sortKey);
    for (const Row &r : v.rows) {
        QString s = u"R"_s + r.path + F + QString::number(r.blockIndex) + F + QString::number(r.line) + F
                    + QString::number(r.ownEndLine) + F + (r.task ? r.task->text : u"-"_s) + F + r.title + F + r.cover
                    + F + r.coverKind + F + date(r.date) + F + QString::number(r.group);
        for (const Cell &c : r.cells)
            s += u'\n' + u"  "_s + c.markdown + F + c.text + F + enc(c.value) + F + (c.empty ? u"1"_s : u"0"_s)
                 + (c.error ? u"1"_s : u"0"_s) + F + c.target;
        out.append(s);
    }
    for (const Group &g : v.groups) {
        QStringList rows;
        for (const int r : g.rows)
            rows.append(QString::number(r));
        out.append(u"G"_s + g.key + F + g.label + F + g.value + F + rows.join(u',') + F + g.summaryTexts.join(J) + F
                   + (g.droppable ? u"1"_s : u"0"_s));
    }
    const NewRow &n = v.newRow;
    QStringList props;
    for (const auto &[k, val] : n.properties)
        props.append(k + u'=' + val);
    out.append(u"W"_s + (n.possible ? u"1"_s : u"0"_s) + (n.task ? u"1"_s : u"0"_s) + F + n.folder + F
               + n.tags.join(J) + F + props.join(J) + F + n.taskPage);
    return out.join(u'\n');
}

QString dumpEdit(const RowEdit &e)
{
    return QString::number(int(e.field)) + F + e.key + F + enc(e.value) + F + e.type + F
           + (e.blockRow ? u"1"_s : u"0"_s) + F + QString::number(e.line) + F + QString::number(e.ownEndLine);
}

QString dumpOutcome(const EditOutcome &o)
{
    return (o.changed ? u"1"_s : u"0"_s) + F + o.error + F + o.content;
}

/// The view's edits: moves, days, new pages and tasks.
QString viewEdits(const ViewResult &v, const VaultIndex &index, QDate today)
{
    QStringList out;
    const qsizetype rows = std::min<qsizetype>(v.rows.size(), 8);
    for (qsizetype r = 0; r < rows; ++r) {
        const Row &row = v.rows.at(r);
        for (qsizetype g = 0; g < std::min<qsizetype>(v.groups.size(), 8); ++g) {
            const std::optional<RowEdit> e = moveEdit(v, row, row.group, int(g));
            if (!e) {
                out.append(u"m-"_s);
                continue;
            }
            out.append(u"m"_s + dumpEdit(*e) + u'\n' + dumpOutcome(applyRowEdit(index.content(row.path), *e, today)));
        }
        if (v.kind == ViewKind::Calendar) {
            for (const int day : {3, 17}) {
                const QDate d(v.month.year(), v.month.month(), day);
                const std::optional<RowEdit> e = dateEdit(v, row, d);
                if (!e) {
                    out.append(u"d-"_s);
                    continue;
                }
                out.append(u"d"_s + dumpEdit(*e) + u'\n'
                           + dumpOutcome(applyRowEdit(index.content(row.path), *e, today)));
            }
        }
    }
    const QDate day = v.kind == ViewKind::Calendar ? v.month.addDays(9) : QDate();
    for (qsizetype g = -1; g < std::min<qsizetype>(v.groups.size(), 8); ++g) {
        out.append(u"p"_s + newPageContent(v, int(g), day));
        out.append(u"t"_s + newTaskLines(v, u"Nowe  zadanie\tżółw"_s, int(g), day, g % 2 ? u"\r\n"_s : u"\n"_s));
    }
    return out.join(u'\n');
}

ViewOptions viewOptions(const QStringList &f, qsizetype at)
{
    ViewOptions o;
    o.currentPath = f.at(at);
    o.today = QDate::fromString(f.at(at + 1), Qt::ISODate);
    o.now = QDateTime::fromString(f.at(at + 2), Qt::ISODate);
    o.month = QDate::fromString(f.at(at + 3), Qt::ISODate);
    o.weekStart = Qt::DayOfWeek(f.at(at + 4).toInt());
    o.maxSteps = f.at(at + 5).toLongLong();
    o.defaultLimit = f.at(at + 6).toInt();
    o.newPagesFolder = f.at(at + 7);
    o.stat = [](const VaultPath &path) -> std::optional<FileStat> {
        if (path.startsWith(u'x'))
            return std::nullopt;
        const qint64 bytes = path.toUtf8().size();
        return FileStat{path, false, bytes * 13, 1761440400000LL + bytes * 1800000LL};
    };
    return o;
}

QString dumpBase(const Base &b)
{
    QStringList out;
    QStringList formulas;
    for (const auto &[name, e] : b.formulas)
        formulas.append(name);
    out.append(u"F"_s + formulas.join(J));
    QStringList summaries;
    for (const auto &[name, e] : b.summaries)
        summaries.append(name);
    out.append(u"U"_s + summaries.join(J));
    QStringList names;
    for (auto it = b.displayNames.cbegin(); it != b.displayNames.cend(); ++it)
        names.append(it.key() + u'=' + it.value());
    names.sort();
    out.append(u"D"_s + names.join(J));
    out.append(u"P"_s + b.problems.join(J));
    for (const BaseView &v : b.views) {
        QStringList sort;
        for (const BaseSort &s : v.sort)
            sort.append(s.property + (s.descending ? u"↓"_s : u"↑"_s));
        QStringList sums;
        for (const auto &[p, n] : v.summaries)
            sums.append(p + u'=' + n);
        out.append(u"V"_s + v.type + F + viewKindName(v.kind) + F + v.name + F + (v.filters ? u"1"_s : u"0"_s) + F
                   + v.order.join(J) + F + sort.join(J) + F
                   + (v.groupBy ? v.groupBy->property + (v.groupBy->descending ? u"↓"_s : u"↑"_s) : u"-"_s) + F
                   + (v.groupOrder ? v.groupOrder->join(J) : u"-"_s) + F + QString::number(v.limit) + F
                   + sums.join(J) + F + v.image + F + v.notice);
    }
    return out.join(u'\n');
}

QString session(const QString &script)
{
    VaultIndex index;
    QStringList out;
    for (const QString &record : script.split(R)) {
        const QStringList f = record.split(F);
        const QString &kind = f.at(0);
        if (kind == u"N") {
            index.update(f.at(1), f.at(2));
        } else if (kind == u"V") {
            const ViewOptions o = viewOptions(f, 1);
            const auto parsed = parseQuery(f.at(9));
            if (const QString *e = std::get_if<QString>(&parsed)) {
                out.append(u"PERR "_s + *e);
                continue;
            }
            const Query &q = std::get<Query>(parsed);
            QueryOptions qo;
            qo.currentPath = o.currentPath;
            qo.now = o.now.time();
            qo.defaultLimit = q.view == QueryView::Calendar ? MaxQueryLimit : o.defaultLimit;
            const QueryResult r = runQuery(q, index, o.today, o.weekStart, qo);
            const auto built = buildQueryView(q, r, index, o);
            if (const QString *e = std::get_if<QString>(&built)) {
                out.append(u"ERR "_s + *e);
                continue;
            }
            const ViewResult &v = std::get<ViewResult>(built);
            out.append(dumpView(v) + u'\n' + viewEdits(v, index, o.today) + u"\nc"_s + columnNames(q, v).join(J));
        } else if (kind == u"B") {
            const ViewOptions o = viewOptions(f, 1);
            const auto parsed = parseBase(f.at(10));
            if (const QString *e = std::get_if<QString>(&parsed)) {
                out.append(u"PERR "_s + *e);
                continue;
            }
            const Base &b = std::get<Base>(parsed);
            const auto built = runBase(b, f.at(9).toInt(), index, o);
            QString s = dumpBase(b) + u'\n';
            if (const QString *e = std::get_if<QString>(&built))
                s += u"ERR "_s + *e;
            else
                s += dumpView(std::get<ViewResult>(built)) + u'\n'
                     + viewEdits(std::get<ViewResult>(built), index, o.today);
            out.append(s);
        } else if (kind == u"W") {
            const int view = f.at(3).toInt();
            const QStringList items = f.at(4).isEmpty() ? QStringList() : f.at(4).split(I);
            std::optional<QString> r;
            if (f.at(1) == u"O") {
                r = setBaseViewOrder(f.at(2), view, items);
            } else {
                QList<BaseSort> sort;
                for (const QString &i : items)
                    sort.append(BaseSort{i.chopped(1), i.endsWith(u'D')});
                r = setBaseViewSort(f.at(2), view, sort);
            }
            out.append(r ? u"Y"_s + *r : u"NONE"_s);
        } else if (kind == u"S") {
            QList<QVariant> values;
            if (!f.at(2).isEmpty()) {
                for (const QString &v : f.at(2).split(J))
                    values.append(dec(v));
            }
            out.append(summarize(f.at(1), values));
        } else if (kind == u"E") {
            RowEdit e;
            e.field = EditField(f.at(2).toInt());
            e.key = f.at(3);
            e.value = dec(f.at(4));
            e.type = f.at(5);
            e.blockRow = f.at(6) == u"1";
            e.line = f.at(7).toInt();
            e.ownEndLine = f.at(8).toInt();
            out.append(dumpOutcome(applyRowEdit(f.at(1), e, QDate::fromString(f.at(9), Qt::ISODate))));
        } else if (kind == u"O") {
            out.append(setQueryOption(f.at(1), f.at(2), f.at(3)));
        } else if (kind == u"L") {
            out.append(queryList(f.at(1).isEmpty() ? QStringList() : f.at(1).split(I)));
        }
    }
    return out.join(R);
}

} // namespace

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    std::string line;
    while (std::getline(std::cin, line)) {
        const QByteArray script = QByteArray::fromHex(QByteArray::fromStdString(line));
        const QByteArray dump = session(QString::fromUtf8(script)).toUtf8();
        std::cout << dump.toHex().toStdString() << '\n';
        std::cout.flush();
    }
    return 0;
}
