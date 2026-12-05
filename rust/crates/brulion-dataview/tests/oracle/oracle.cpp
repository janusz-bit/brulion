// The C++ dataview module for the Rust port's differential test (tests/oracle/generate.py,
// tests/qt_oracle.rs). Build with tests/oracle/build.sh (inside `nix develop`, against a build
// folder holding brulion_core_dataview). Run with TZ=Europe/Warsaw. Each stdin line is the hex of
// one session (records joined by U+001E, fields by U+001F); each output line the hex of the
// session's dump (one item per record that asks something, joined by U+001E):
//   N path content           index.update
//   Q current now steps limit source       runQuery (now "yyyy-MM-ddTHH:mm:ss")
//   E syntax current now steps path source  parseExpression + Evaluator::evaluate on file(path)
//   I current now steps source              evaluateInline
//   C source                                isCalendarQuery
// The stat of a path: size = UTF-8 bytes × 13, mtime = 1761440400000 + bytes × 1800000 (around
// the end of summer time 2025 in Warsaw); none for paths starting with "x".
#include "dataview/dataview.h"
#include "dataview/eval_p.h"
#include "dataview/expression.h"

#include <QCoreApplication>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::dataview;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString num(double n)
{
    return QString::number(n, 'g', 17);
}

QString dumpValue(const Value &v, int depth = 0)
{
    if (depth > 70)
        return u"…"_s;
    switch (v.type()) {
    case Value::Type::Null: return u"N"_s;
    case Value::Type::Boolean: return v.asBool() ? u"T"_s : u"F"_s;
    case Value::Type::Number: return u"n"_s + num(v.asNumber());
    case Value::Type::String: return u"s\""_s + v.asString() + u'"';
    case Value::Type::Date:
        return u"d"_s + v.asDate().at.toString(u"yyyy-MM-dd HH:mm:ss.zzz"_s) + u'/'
               + QString::number(v.asDate().at.toMSecsSinceEpoch()) + (v.asDate().hasTime ? u"t"_s : u""_s);
    case Value::Type::Duration:
        return u"u"_s + QString::number(v.asDuration().months) + u'/' + QString::number(v.asDuration().ms);
    case Value::Type::Link: {
        const LinkValue &l = v.asLink();
        return u"l["_s + l.path + u'|' + l.display + u'#' + l.subpath + (l.embed ? u"!"_s : u""_s)
               + (l.resolved ? u"+"_s : u"-"_s) + u']';
    }
    case Value::Type::List: {
        QStringList parts;
        for (const Value &item : v.asList())
            parts.append(dumpValue(item, depth + 1));
        return u"["_s + parts.join(u',') + u']';
    }
    case Value::Type::Object: {
        try {
            return u"o{"_s + basesTypeName(v) + u':' + v.asObject().keys().join(u',') + u'}';
        } catch (const EvalError &e) {
            return u"o!"_s + e.message;
        }
    }
    case Value::Type::Function: return u"fn"_s;
    }
    return {};
}

QString dumpResult(const std::variant<Result, QString> &r)
{
    if (const QString *e = std::get_if<QString>(&r))
        return u"ERR "_s + *e;
    const Result &res = std::get<Result>(r);
    QStringList out;
    out.append(u"T"_s + QString::number(int(res.type)) + u" F"_s + res.dateField + u" #"_s + QString::number(res.total));
    out.append(u"H"_s + res.headers.join(F));
    const auto row = [](const Row &row) {
        QString s = u"R"_s + row.path + F + QString::number(row.blockIndex) + F;
        if (row.task)
            s += QString::number(row.task->line) + F + row.task->text;
        else
            s += F;
        s += F + (row.date.isValid() ? row.date.toString(Qt::ISODate) : QString()) + F + row.cells.join(F);
        return s;
    };
    for (const Row &r : res.rows)
        out.append(row(r));
    for (const Group &g : res.groups) {
        out.append(u"G"_s + g.key + F + g.label);
        for (const Row &r : g.rows)
            out.append(row(r));
    }
    return out.join(u'\n');
}

Options options(const QStringList &f, qsizetype at)
{
    Options o;
    o.currentPath = f.at(at);
    o.now = QDateTime::fromString(f.at(at + 1), Qt::ISODate);
    o.maxSteps = f.at(at + 2).toLongLong();
    o.stat = [](const VaultPath &path) -> std::optional<FileStat> {
        if (path.startsWith(u'x'))
            return std::nullopt;
        const qint64 bytes = path.toUtf8().size();
        return FileStat{path, false, bytes * 13, 1761440400000LL + bytes * 1800000LL};
    };
    return o;
}

template<typename Work>
QString guarded(Work work)
{
    try {
        return work();
    } catch (const EvalError &e) {
        return u"THROW "_s + e.message;
    }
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
        } else if (kind == u"Q") {
            Options o = options(f, 1);
            o.defaultLimit = f.at(4).toInt();
            const auto parsed = parseQuery(f.at(5));
            if (const QString *e = std::get_if<QString>(&parsed))
                out.append(u"PERR "_s + *e);
            else
                out.append(guarded([&] { return dumpResult(runQuery(std::get<Query>(parsed), index, o)); }));
        } else if (kind == u"E") {
            const Syntax syntax = f.at(1) == u"B" ? Syntax::Bases : Syntax::Dataview;
            const Options o = options(f, 2);
            const auto parsed = parseExpression(f.at(6), syntax);
            if (const QString *e = std::get_if<QString>(&parsed)) {
                out.append(u"PERR "_s + *e);
                continue;
            }
            const Expression &expr = std::get<Expression>(parsed);
            QString s = u"P"_s + expr.property() + F + expr.formulas().join(u',') + u'\n';
            Evaluator e(index, o);
            const Value row = e.file(f.at(5));
            const auto v = e.evaluate(expr, row);
            if (const QString *err = std::get_if<QString>(&v)) {
                s += u"ERR "_s + *err + (e.exhausted() ? u" X"_s : QString());
            } else {
                const Value &value = std::get<Value>(v);
                s += u"V "_s + guarded([&] { return dumpValue(value); });
                s += u"\nM "_s + guarded([&] { return toMarkdown(value, index); });
                s += u"\nP "_s + guarded([&] { return toPlainText(value); });
            }
            out.append(s);
        } else if (kind == u"I") {
            const auto v = evaluateInline(f.at(4), index, options(f, 1));
            if (!v)
                out.append(u"none"_s);
            else
                out.append(QString::number(int(v->kind)) + F + v->markdown + F + v->text);
        } else if (kind == u"C") {
            out.append(isCalendarQuery(f.at(1)) ? u"1"_s : u"0"_s);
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
