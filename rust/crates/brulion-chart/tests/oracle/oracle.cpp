// The C++ chart module for the Rust port's differential test (tests/oracle/generate.py). Build
// (inside `nix develop`, from the repository's root, after `scripts/dev-build.sh tst_chart` made
// build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core oracle.cpp -Wl,--start-group build-clang/src/core/*/*.a \
//       build-clang/3rdparty/bearssl/*.a -Wl,--end-group -o oracle $(pkg-config --libs Qt6Core Qt6Network)
// Each stdin line is "<mode> <input as hex>" (fields of the input joined by U+001F); each output
// line the hex of the answer's UTF-8 (a lone surrogate as U+FFFD, as a facade converts it): fields
// joined by U+001F, records by U+001E (tests/qt_oracle.rs writes the same). Numbers as
// QString::number(v, 'g', 17).
#include "chart/chart.h"
#include "diagram/svg.h"

#include <QByteArray>
#include <QStringDecoder>
#include <QStringList>

#include <iostream>
#include <limits>
#include <string>

using namespace brulion;
using namespace brulion::chart;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString n(qint64 v) { return QString::number(v); }
QString d(double v) { return QString::number(v, 'g', 17); }
QString b(bool v) { return v ? u"1"_s : u"0"_s; }

QString paint(const diagram::Paint &p) { return n(int(p.role)) + u'/' + p.color; }

QString pt(QPointF p) { return d(p.x()) + u',' + d(p.y()); }

QString sceneText(const diagram::Scene &s)
{
    QString out = d(s.size.width()) + F + d(s.size.height()) + F + s.title;
    for (const diagram::Item &it : s.items) {
        out += R;
        if (it.type == diagram::Item::Type::Path) {
            out += u"P"_s + F + paint(it.fill) + F + paint(it.stroke) + F + d(it.strokeWidth) + F + n(int(it.dash));
            for (const diagram::PathOp &op : it.path)
                out += F + n(int(op.type)) + u':' + pt(op.p) + u':' + pt(op.c1) + u':' + pt(op.c2);
        } else {
            out += u"T"_s + F + d(it.box.x()) + u',' + d(it.box.y()) + u',' + d(it.box.width()) + u','
                   + d(it.box.height()) + F + it.lines.join(u'|') + F + n(int(it.align)) + F + d(it.fontSize) + F
                   + d(it.lineHeight) + F + b(it.bold) + F + paint(it.color) + F + paint(it.background);
        }
    }
    return out;
}

QString specText(const Spec &s)
{
    return QStringList{n(int(s.type)), n(int(s.source)), n(s.sourceIndex), s.query, s.x, s.y.join(u'|'), s.title,
                       n(s.xLine), n(s.yLine), n(s.sourceLine)}
            .join(F);
}

QString errorText(const Error &e)
{
    return u"E"_s + F + n(int(e.code)) + F + n(e.line) + F + e.detail + F + e.message();
}

QString dataText(const Data &data)
{
    QString out = data.labels.join(u'|') + F + data.labelsName;
    for (const Series &s : data.series) {
        out += F + s.name + u':';
        for (const double v : s.values)
            out += d(v) + u';';
    }
    return out;
}

calc::CalcLocale localeOf(const QString &s)
{
    return s == u"1" ? calc::CalcLocale::English : s == u"2" ? calc::CalcLocale::German : calc::CalcLocale::Polish;
}

QString answer(const QString &mode, const QString &input)
{
    const QStringList f = input.split(F);
    const auto at = [&](int i) { return f.value(i); };
    if (mode == u"spec") {
        const SpecResult r = parseSpec(input);
        return r.error ? errorText(*r.error) : specText(r.spec);
    }
    // render: page, chart line, chart source, width, locale, font size, description's bound
    // query: groups ("label=value" joined by U+001E), error, chart source, width, locale, font size, bound
    PageSources page;
    QString source;
    int base = 0;
    if (mode == u"render") {
        page = pageSources(at(0), at(1).toInt(), localeOf(at(4)));
        source = at(2);
        base = 3;
    } else if (mode == u"query") {
        QueryCounts counts;
        for (const QString &g : at(0).split(R, Qt::SkipEmptyParts)) {
            const qsizetype eq = g.lastIndexOf(u'=');
            counts.groups.append({g.left(eq), g.sliced(eq + 1).toDouble()});
        }
        counts.error = at(1);
        page.runQuery = [counts](const QString &) { return counts; };
        page.locale = localeOf(at(4));
        source = at(2);
        base = 3;
    } else {
        return u"?"_s;
    }
    LayoutOptions options;
    options.width = at(base).toDouble();
    options.locale = localeOf(at(base + 1));
    options.metrics = diagram::approximateMetrics(at(base + 2).toDouble());
    const Result r = render(source, page, options);
    if (r.error)
        return errorText(*r.error) + R + specText(r.spec);
    const diagram::Palette dark = diagram::darkPalette();
    return specText(r.spec) + R + dataText(r.data) + R
           + describeChart(r.spec, r.data, options.locale, at(base + 3).toLongLong()) + R + sceneText(r.scene) + R
           + diagram::toSvg(r.scene, diagram::lightPalette(), &dark);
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
