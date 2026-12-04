// The C++ canvas module for the Rust port's differential test (tests/oracle/generate.py). Build
// (inside `nix develop`, after `scripts/dev-build.sh brulion_core_canvas` made build-clang; B is the
// build folder, S the repository's src/core):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I $S oracle.cpp $B/src/core/canvas/libbrulion_core_canvas.a \
//       $B/src/core/markdown/libbrulion_core_markdown.a $B/src/core/dates/libbrulion_core_dates.a \
//       $B/src/core/text/libbrulion_core_text.a $B/src/core/util/libbrulion_core_util.a \
//       -o oracle $(pkg-config --libs Qt6Core)
// Each stdin line is "<mode> <input as hex>" (fields of the input joined by U+001F); each output
// line the hex of the answer's UTF-8: fields joined by U+001F, records by U+001E
// (tests/qt_oracle.rs writes the same). The edit scripts draw from the same 64-bit LCG as the Rust.
#include "canvas/canvas.h"
#include "canvas/edit.h"
#include "canvas/geometry.h"
#include "canvas/indextext.h"
#include "canvas/json_p.h"
#include "canvas/merge.h"
#include "canvas/svg.h"

#include <QByteArray>
#include <QStringDecoder>
#include <QStringList>

#include <algorithm>
#include <cstring>
#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::canvas;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString n(qint64 v) { return QString::number(v); }
QString d(double v) { return QString::number(v, 'g', 17); }
QString b(bool v) { return v ? u"1"_s : u"0"_s; }
QString pt(const QPointF &p) { return d(p.x()) + u',' + d(p.y()); }
QString rect(const QRectF &r) { return d(r.x()) + u',' + d(r.y()) + u',' + d(r.width()) + u',' + d(r.height()); }

QString sorted(const QSet<QString> &s)
{
    QStringList l(s.cbegin(), s.cend());
    std::ranges::sort(l, [](const QString &a, const QString &c) { return a.toUtf8() < c.toUtf8(); });
    return l.join(u'|');
}

QString describe(const Canvas &c)
{
    QString out = u"layout"_s + F + b(bool(c.layout)) + F + n(c.nodes.size()) + F + n(c.edges.size());
    for (const Node &x : c.nodes) {
        const NodeStyle s = nodeStyle(x);
        out += R + QStringList{x.id, x.type, d(x.x), d(x.y), d(x.width), d(x.height), x.color, x.text, x.file,
                               x.subpath, x.url, x.label, x.background, x.backgroundStyle, b(x.changed()), s.shape,
                               s.border, s.textAlign}
                           .join(F);
    }
    for (const Edge &e : c.edges)
        out += R + QStringList{e.id, e.fromNode, e.toNode, e.fromSide, e.toSide, e.fromEnd, e.toEnd, e.color, e.label,
                               b(e.changed()), b(e.arrowAtStart()), b(e.arrowAtEnd())}
                           .join(F);
    return out;
}

QString shapeText(const EdgeShape &s)
{
    QStringList arrows;
    for (const QPointF &p : s.startArrow)
        arrows.append(pt(p));
    arrows.append(u"/"_s);
    for (const QPointF &p : s.endArrow)
        arrows.append(pt(p));
    return QStringList{b(s.valid), pt(s.start), pt(s.c1), pt(s.c2), pt(s.end), arrows.join(u' '), pt(s.labelPoint),
                       sideName(s.fromSide), sideName(s.toSide), s.valid ? svgPath(s) : QString()}
            .join(F);
}

QString geometry(const Canvas &c)
{
    QString out = u"bounds"_s + F + rect(bounds(c));
    for (const Node &x : c.nodes)
        out += F + rect(nodeRect(x));
    for (const Edge &e : c.edges) {
        const EdgeShape s = edgeShape(c, e);
        out += R + shapeText(s);
        if (s.valid)
            out += F + d(distanceTo(s, QPointF(0, 0))) + F + pt(bezierPoint(s, 0.25));
    }
    const QRectF bb = bounds(c).adjusted(-50, -50, 50, 50);
    out += R + u"hits"_s;
    for (int i = 0; i <= 6; ++i) {
        for (int j = 0; j <= 6; ++j) {
            const QPointF p(bb.left() + bb.width() * i / 6, bb.top() + bb.height() * j / 6);
            out += F + n(nodeAt(c, p)) + u'/' + n(nodeAt(c, p, true, 12)) + u'/' + n(edgeAt(c, p, 6));
        }
    }
    const QRectF quarter(bb.x(), bb.y(), bb.width() / 2, bb.height() / 2);
    out += R + sorted(nodesIn(c, quarter, false)) + F + sorted(nodesIn(c, quarter, true));
    QSet<QString> groups;
    for (const Node &x : c.nodes) {
        if (x.isGroup()) {
            out += F + x.id + u':' + sorted(groupContents(c, x.id));
            groups.insert(x.id);
        }
    }
    out += F + sorted(withGroupContents(c, groups));
    if (!c.nodes.isEmpty()) {
        const QRectF r = nodeRect(c.nodes.first());
        for (const QPointF p : {bb.topLeft(), bb.center(), r.center() + QPointF(1, 3)}) {
            out += F + sideName(nearestSide(r, p));
            out += F + shapeText(looseShape(r, nearestSide(r, p), p));
        }
    }
    return out;
}

QString noteText(const ParsedNote &note)
{
    QString out = note.title + F + note.tags.join(u'|') + F + n(note.blocks.size()) + F + n(note.tasks.size()) + F
                  + n(note.reminders.size()) + F + n(note.blockIds.size()) + F + n(note.properties.size()) + F
                  + n(note.frontmatter.size()) + F + n(note.aliases.size()) + F + b(bool(note.journalDate));
    for (const Link &l : note.links)
        out += F + QStringList{n(int(l.kind)), l.target, l.heading, l.blockId, l.display, n(l.line)}.join(u'|');
    for (const Heading &h : note.headings)
        out += F + n(h.level) + u'|' + h.text + u'|' + n(h.line);
    for (const Block &bl : note.blocks)
        out += F + n(bl.line) + u'|' + n(bl.endLine) + u'|' + bl.tags.join(u',') + u'|' + b(bool(bl.task)) + u'|'
               + n(bl.reminders.size()) + u'|' + bl.id + u'|' + n(bl.properties.size());
    return out;
}

QString indexing(const Canvas &c)
{
    const IndexText t = indexText(c);
    QString out = t.text;
    for (const IndexSegment &s : t.segments)
        out += F + n(s.firstLine) + u'-' + n(s.lastLine) + u':' + s.nodeId + u':' + s.edgeId;
    const int lines = int(t.text.count(u'\n')) + 2;
    out += R;
    for (int i = 0; i <= lines; ++i) {
        QString edge;
        out += nodeAtLine(t, i, &edge) + u'/' + edge + u' ';
    }
    out += R + noteText(indexNote(u"Plany/Tablica Ąę.canvas"_s, t.text));
    return out;
}

SvgOptions fancy()
{
    SvgOptions o;
    o.dark = true;
    o.padding = 10;
    o.maxPixels = 500;
    o.fontFamily = u"Inter & \"<x>\""_s;
    o.pictureDataUrl = [](const QString &path) {
        if (path.endsWith(u".png"))
            return u"data:image/png;base64,iVBORw0KGgo=\n "_s;
        if (path.endsWith(u".jpg"))
            return u"javascript:alert(1)"_s;
        return QString();
    };
    o.noteText = [](const QString &path, const QString &sub) {
        return u"# "_s + path + u"\n- [ ] "_s + sub + u"\n> cytat **ważny**\n```\nkod ąę\n```\n1) punkt"_s;
    };
    return o;
}

QString pictures(const Canvas &c)
{
    const SvgOptions plain;
    const SvgOptions dark = fancy();
    QString out = toSvg(c, plain) + R + toSvg(c, dark) + R + d(svgSize(c, plain).width()) + F
                  + d(svgSize(c, plain).height()) + F + d(svgSize(c, dark).width()) + F + d(svgSize(c, dark).height());
    for (const Node &x : c.nodes) {
        for (const QString shape : {u"diamond"_s, u"parallelogram"_s, u"document"_s, u"predefined-process"_s,
                                    u"database"_s, u"pill"_s})
            out += F + outlinePath(shape, QSizeF(x.width, x.height));
    }
    return out;
}

// ---- the edit scripts (the same in tests/qt_oracle.rs) ------------------------------------------

struct Rng {
    quint64 state;
    quint32 next()
    {
        state = state * 6364136223846793005ULL + 1442695040888963407ULL;
        return quint32(state >> 33);
    }
};

const QStringList Texts{u"Zażółć gęślą jaźń"_s,
                        u"# Plan\n\n- [ ] zadanie 📅 2026-11-21\n- [[Dom]] i #remont"_s,
                        QString(),
                        u"```js\nlet a = 1"_s,
                        u"---\ntags: [x]\n---\nkey:: value"_s,
                        u"\"cudzysłów\" \\ \t\n\u0001 😀 ŁÓDŹ"_s,
                        u"Zobacz [[Projekty/Kuchnia.md#Szafki]] i ![[a.png]]\r\n\r\n"_s,
                        u"<!-- komentarz"_s,
                        u"$$\nx^2"_s,
                        u"  "_s};
const QStringList Files{u"Projekty/Kuchnia.md"_s, u"assets/płytki.jpg"_s, u"a.png"_s, u"C#.md"_s,
                        u"a/[Szkic] 1.png"_s,   u"Inny.canvas"_s,       QString(), u"dok.PDF"_s};
const QStringList Subpaths{QString(), u"#Szafki"_s, u"Ogród"_s, u"#^abc"_s, u"#a|b"_s};
const QStringList Urls{u"https://example.com/żółw"_s, u"nie adres"_s, u"mailto:a@b.pl"_s, u"https://a b"_s,
                       QString(), u"http://[::1]/x"_s};
const QStringList Labels{u"Etap 1"_s, QString(), u"  Długa   etykieta\tz  odstępami  "_s, u"<b>&</b>"_s,
                         u"😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀"
                         u"😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀"
                         u"😀😀😀😀😀😀😀"_s};
const QStringList Sides{QString(), u"top"_s, u"right"_s, u"bottom"_s, u"left"_s, u"diagonal"_s};
const QStringList Colors{u"1"_s, u"6"_s, u"7"_s, u"#ABC"_s, u"#ff8800"_s, QString(), u"red"_s, u" 3 "_s};
const QStringList Styles{u"cover"_s, u"ratio"_s, u"bogus"_s, QString()};

QString pickNode(Rng &r, const Canvas &c)
{
    const quint32 v = r.next();
    return c.nodes.isEmpty() ? QString() : c.nodes.at(v % quint32(c.nodes.size())).id;
}

QString pickEdge(Rng &r, const Canvas &c)
{
    const quint32 v = r.next();
    return c.edges.isEmpty() ? QString() : c.edges.at(v % quint32(c.edges.size())).id;
}

const QString &pick(Rng &r, const QStringList &l) { return l.at(r.next() % quint32(l.size())); }

double coord(Rng &r) { return double(int(r.next() % 2001) - 1000) / 4; }

QRectF rectOf(Rng &r)
{
    const double x = coord(r);
    const double y = coord(r);
    const double w = double(int(r.next() % 600) - 100) / 2;
    const double h = double(int(r.next() % 400) - 50) / 2;
    return QRectF(x, y, w, h);
}

QSet<QString> nodeSet(Rng &r, const Canvas &c)
{
    QSet<QString> s;
    const quint32 count = 1 + r.next() % 3;
    for (quint32 i = 0; i < count; ++i)
        s.insert(pickNode(r, c));
    return s;
}

Canvas edited(Canvas c, quint64 seed, int steps, QString *log)
{
    Rng r{seed};
    int counter = 0;
    const IdSource ids = [&counter] { return u"x"_s + QString::number(++counter); };
    for (int step = 0; step < steps; ++step) {
        const quint32 op = r.next() % 24;
        *log += n(op) + u' ';
        switch (op) {
        case 0: {
            const QString &t = pick(r, Texts);
            const QRectF rr = rectOf(r);
            c = addNode(c, makeTextNode(t, rr, ids));
            break;
        }
        case 1: {
            const QString &f = pick(r, Files);
            const QString &s = pick(r, Subpaths);
            const QRectF rr = rectOf(r);
            c = addNode(c, makeFileNode(f, s, rr, ids));
            break;
        }
        case 2: {
            const QString &u = pick(r, Urls);
            const QRectF rr = rectOf(r);
            c = addNode(c, makeLinkNode(u, rr, ids));
            break;
        }
        case 3: {
            const QString from = pickNode(r, c);
            const QString &fs = pick(r, Sides);
            const QString to = pickNode(r, c);
            const QString &ts = pick(r, Sides);
            QString id;
            c = connectNodes(c, from, fs, to, ts, &id, ids);
            *log += id + u' ';
            break;
        }
        case 4: {
            const QSet<QString> nodes = nodeSet(r, c);
            const QString e = pickEdge(r, c);
            c = removeItems(c, (r.next() % 2) ? nodes : QSet<QString>(), {e});
            break;
        }
        case 5: {
            const QSet<QString> nodes = nodeSet(r, c);
            const double dx = (r.next() % 3) ? coord(r) : 0;
            const double dy = coord(r);
            c = moveNodes(c, nodes, {dx, dy});
            break;
        }
        case 6: {
            const QString id = pickNode(r, c);
            const QRectF rr = rectOf(r);
            c = setNodeRect(c, id, rr);
            break;
        }
        case 7: {
            const QString id = pickNode(r, c);
            c = setNodeText(c, id, pick(r, Texts));
            break;
        }
        case 8: {
            const QString id = pickNode(r, c);
            const QString &f = pick(r, Files);
            const QString &s = pick(r, Subpaths);
            c = setNodeFile(c, id, f, s);
            break;
        }
        case 9: {
            const QString id = pickNode(r, c);
            c = setNodeUrl(c, id, pick(r, Urls));
            break;
        }
        case 10: {
            const QString id = pickNode(r, c);
            c = setGroupLabel(c, id, pick(r, Labels));
            break;
        }
        case 11: {
            const QString id = pickNode(r, c);
            const QString &f = pick(r, Files);
            const QString &s = pick(r, Styles);
            c = setGroupBackground(c, id, f, s);
            break;
        }
        case 12: {
            const QSet<QString> nodes = nodeSet(r, c);
            const QString e = pickEdge(r, c);
            c = setColor(c, nodes, {e}, pick(r, Colors));
            break;
        }
        case 13: {
            const QString e = pickEdge(r, c);
            c = setEdgeLabel(c, e, pick(r, Labels));
            break;
        }
        case 14: {
            const QString e = pickEdge(r, c);
            const bool start = r.next() % 2;
            const bool end = r.next() % 2;
            c = setEdgeEnds(c, {e}, start, end);
            break;
        }
        case 15: {
            const QString e = pickEdge(r, c);
            const QString &fs = pick(r, Sides);
            const QString &ts = pick(r, Sides);
            c = setEdgeSides(c, e, fs, ts);
            break;
        }
        case 16: {
            const QString e = pickEdge(r, c);
            c = reverseEdges(c, {e});
            break;
        }
        case 17: {
            const QSet<QString> nodes = nodeSet(r, c);
            const double dx = coord(r);
            const double dy = coord(r);
            QStringList copies;
            c = duplicate(c, nodes, {dx, dy}, &copies, ids);
            *log += copies.join(u',') + u' ';
            break;
        }
        case 18: {
            const QSet<QString> nodes = nodeSet(r, c);
            QString id;
            c = group(c, nodes, pick(r, Labels), &id, ids);
            *log += id + u' ';
            break;
        }
        case 19: {
            const QSet<QString> nodes = nodeSet(r, c);
            c = ungroup(c, nodes);
            break;
        }
        case 20: {
            const QSet<QString> nodes = nodeSet(r, c);
            c = align(c, nodes, Align(r.next() % 6));
            break;
        }
        case 21: {
            QSet<QString> nodes = nodeSet(r, c);
            nodes.unite(nodeSet(r, c));
            const bool horizontal = r.next() % 2;
            c = distribute(c, nodes, horizontal);
            break;
        }
        case 22: {
            const QSet<QString> nodes = nodeSet(r, c);
            c = reorder(c, nodes, Order(r.next() % 4));
            break;
        }
        case 23: {
            const QSet<QString> nodes = nodeSet(r, c);
            const double x = coord(r);
            const double y = coord(r);
            const std::optional<Canvas> fragment = parseFragment(fragmentText(c, nodes));
            if (fragment) {
                QStringList pasted;
                c = paste(c, *fragment, {x, y}, &pasted, ids);
                *log += pasted.join(u',') + u' ';
            }
            break;
        }
        }
    }
    return c;
}

QString answer(const QString &mode, const QString &input)
{
    const QStringList f = input.split(F);
    const auto at = [&](int i) { return f.value(i); };
    if (mode == u"read") {
        const ReadResult r = readCanvas(input);
        if (!r.canvas)
            return u"E"_s + n(int(r.error));
        const Canvas &c = *r.canvas;
        return describe(c) + R + writeCanvas(c) + R + geometry(c) + R + indexing(c) + R
               + fragmentText(c, QSet<QString>{c.nodes.isEmpty() ? QString() : c.nodes.first().id});
    }
    if (mode == u"svg") {
        const ReadResult r = readCanvas(input);
        return r.canvas ? pictures(*r.canvas) : u"E"_s + n(int(r.error));
    }
    if (mode == u"edit") { // text, seed, steps
        const ReadResult r = readCanvas(at(0));
        if (!r.canvas)
            return u"E"_s + n(int(r.error));
        QString log;
        const Canvas c = edited(*r.canvas, at(1).toULongLong(), at(2).toInt(), &log);
        const QString text = writeCanvas(c);
        const ReadResult back = readCanvas(text);
        return log + R + describe(c) + R + text + R + (back.canvas ? describe(*back.canvas) : u"E"_s) + R
               + geometry(c) + R + indexing(c);
    }
    if (mode == u"merge") { // base text, seed ours, seed theirs, steps
        const ReadResult r = readCanvas(at(0));
        if (!r.canvas)
            return u"E"_s + n(int(r.error));
        QString log;
        const Canvas base = *r.canvas;
        const Canvas ours = edited(base, at(1).toULongLong(), at(3).toInt(), &log);
        const Canvas theirs = edited(base, at(2).toULongLong(), at(3).toInt(), &log);
        const Canvas m = merge(&base, ours, theirs);
        const Canvas u = merge(nullptr, ours, theirs);
        const MergeCounts mc = mergeCounts(ours, theirs, m);
        const std::optional<QString> files =
                mergeCanvasFiles(writeCanvas(base), writeCanvas(ours), writeCanvas(theirs));
        return log + R + describe(m) + R + writeCanvas(m) + R + describe(u) + R + writeCanvas(u) + R
               + QStringList{n(mc.ours), n(mc.theirs), n(mc.common), n(mc.onlyOurs), n(mc.onlyTheirs), n(mc.changed),
                             n(mc.merged)}
                         .join(F)
               + R + (files ? *files : u"-"_s);
    }
    if (mode == u"files") // base, local, remote
        return mergeCanvasFiles(at(0), at(1), at(2)).value_or(u"-"_s);
    if (mode == u"rewrite") {
        int paths = -1;
        const std::optional<QString> out = rewriteCanvas(
                input,
                [](const QString &t) {
                    QString s = t;
                    return s.replace(u"[[Dom"_s, u"[[Archiwum/Dom"_s);
                },
                [](const QString &p) {
                    if (p.startsWith(u"Projekty/"))
                        return u"Archiwum/"_s + p.mid(9);
                    return p == u"a.png" ? QString() : p == u"b.png" ? u"obrazy/b.png"_s : p;
                },
                &paths);
        return out ? *out + F + n(paths) : u"-"_s;
    }
    if (mode == u"fragment") {
        const std::optional<Canvas> c = parseFragment(input);
        return c ? describe(*c) + R + writeCanvas(*c) : u"-"_s;
    }
    if (mode == u"lines") { // markdown, chars, max lines
        QList<int> levels;
        const QStringList lines = plainLines(at(0), at(1).toInt(), at(2).toInt(), &levels);
        QString out;
        for (qsizetype i = 0; i < lines.size(); ++i)
            out += lines.at(i) + F + n(levels.at(i)) + R;
        return out;
    }
    if (mode == u"number") { // a double as 16 hex digits of its bits
        const quint64 bits = at(0).toULongLong(nullptr, 16);
        double v;
        std::memcpy(&v, &bits, sizeof v);
        return detail::jsonNumber(v);
    }
    if (mode == u"string")
        return detail::jsonString(input);
    if (mode == u"misc") { // a path, a subpath, a colour
        const QSizeF fs = defaultSize(FileType, at(0));
        return QStringList{b(isCanvasPath(at(0))), canvasTitle(at(0)), fileLink(at(0), at(1)), d(fs.width()),
                           d(fs.height()), colorHex(at(2), false), colorHex(at(2), true), normalizeColor(at(2)),
                           n(presetIndex(at(2))), b(sideFrom(at(2)).has_value())}
                .join(F);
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
        // (Not QString::fromUtf8(), which drops a leading byte order mark: a canvas may start with one.)
        QStringDecoder decoder(QStringDecoder::Utf8, QStringDecoder::Flag::ConvertInitialBom);
        const QString text = decoder(input);
        std::cout << answer(mode, text).toUtf8().toHex().constData() << '\n';
    }
    return 0;
}
