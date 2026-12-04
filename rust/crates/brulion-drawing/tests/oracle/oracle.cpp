// The C++ drawing module for the Rust port's differential test (tests/oracle/generate.py): its
// LZ-String, palette and freehand outline, and the whole module — scenes read and written, the SVG,
// the files, the geometry, the edits, the merge, the clipboard, the backdrop and the plugin files.
// Build (inside `nix develop`, after `scripts/dev-build.sh brulion_core_drawing` made build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core oracle.cpp build-clang/src/core/drawing/libbrulion_core_drawing.a \
//       build-clang/3rdparty/miniz/libbrulion_miniz.a build-clang/src/core/util/libbrulion_core_util.a \
//       -o oracle $(pkg-config --libs Qt6Core)
// Each stdin line is "<mode> <input as hex>" (fields joined by U+001F; the new modes' binary fields
// are hex inside it); each output line the hex of the answer: fields joined by U+001F, records by
// U+001E. Numbers of the model are written as the hex of their bits ("nan" for any NaN), so the
// answers compare exactly. tests/qt_oracle.rs writes the same answers from the Rust port.
#include "drawing/backdrop.h"
#include "drawing/clipboard.h"
#include "drawing/drawingfile.h"
#include "drawing/edit.h"
#include "drawing/excalidraw.h"
#include "drawing/excalidrawmd.h"
#include "drawing/geometry.h"
#include "drawing/lzstring.h"
#include "drawing/merge.h"
#include "drawing/palette.h"
#include "drawing/stroke.h"
#include "drawing/svgwrite.h"

#include <QByteArray>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSet>
#include <QStringList>

#include <bit>
#include <climits>
#include <cmath>
#include <iostream>
#include <memory>
#include <string>

using namespace brulion::drawing;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString hexUnits(QStringView s)
{
    QString out;
    for (const QChar c : s)
        out += QString::number(c.unicode(), 16).rightJustified(4, u'0');
    return out;
}

QString answer(const QString &mode, const QByteArray &bytes)
{
    const QString input = QString::fromUtf8(bytes);
    const QStringList f = input.split(F);
    if (mode == u"outline") { // width, simulate, last, then "x,y,p" points
        OutlineOptions o;
        o.size = f.value(0).toDouble() * 4.25;
        o.simulatePressure = f.value(1) == u"1";
        o.last = f.value(2) == u"1";
        QList<StrokePoint> points;
        for (const QString &p : f.mid(3)) {
            const QStringList c = p.split(u',');
            points.append({c.value(0).toDouble(), c.value(1).toDouble(), c.value(2).toDouble()});
        }
        const QList<QPointF> outline = strokeOutline(points, o);
        return QString::number(outline.size()) + F + outlineToSvgPath(outline) + F + outlineToSvgPath(outline, 10.5, -3.25);
    }
    if (mode == u"number") {
        const double v = input.toDouble();
        QString out;
        for (int d = 0; d <= 4; ++d)
            out += formatNumber(v, d) + F;
        return out;
    }
    if (mode == u"lz") { // UTF-16 units as hex
        QString s;
        for (qsizetype i = 0; i + 4 <= input.size(); i += 4)
            s.append(QChar(char16_t(input.mid(i, 4).toUShort(nullptr, 16))));
        const QString b64 = lzstring::compressToBase64(s);
        const std::optional<QString> back = lzstring::decompressFromBase64(b64);
        return b64 + F + (back ? hexUnits(*back) : u"-"_s);
    }
    if (mode == u"lzd") { // base64, max units
        const std::optional<QString> back = lzstring::decompressFromBase64(f.value(0), f.value(1).toLongLong());
        return back ? hexUnits(*back) : u"-"_s;
    }
    if (mode == u"color") {
        const std::optional<Rgba> c = parseColor(input);
        QString out = c ? colorName(*c) + F + colorName(darkRgba(*c)) : u"-"_s;
        out += R + darkColor(input, u"brak"_s) + F + displayPaper(input, false) + F + displayPaper(input, true) + F
               + displayRule(false, input) + F + displayRule(true, input);
        for (const int opacity : {-5, 0, 30, 40, 81, 100, 130}) {
            Stroke pen;
            pen.color = input;
            pen.opacity = opacity;
            Stroke marker = pen;
            marker.tool = Tool::Highlighter;
            for (const bool dark : {false, true}) {
                const Ink a = displayInk(pen, dark);
                const Ink b = displayInk(marker, dark);
                out += F + a.color + u'/' + QString::number(a.opacity) + u' ' + b.color + u'/' + QString::number(b.opacity);
            }
        }
        if (c) {
            out += R + QString::number(luminance(*c), 'g', 17) + F
                   + QString::number(contrast(*c, Rgba{18, 18, 18, 255}), 'g', 17) + F + (isDarkShade(*c) ? u"1"_s : u"0"_s);
            for (const int opacity : {0, 33, 50, 100})
                out += F + colorName(over(*c, opacity, Rgba{18, 52, 86, 255}));
        }
        return out;
    }
    return u"?"_s;
}

// ---- The whole module (the modes below): an answer is bytes ----------------------------------

const char FB = 0x1f; // fields
const char RB = 0x1e; // records
const char GB = 0x1d; // an op's arguments

/// The answer being written.
struct Out {
    QByteArray b;
    Out &s(const QString &v)
    {
        b += v.toUtf8();
        return *this;
    }
    Out &raw(QByteArrayView v)
    {
        b += v;
        return *this;
    }
    Out &c(char ch)
    {
        b += ch;
        return *this;
    }
    Out &f() { return c(FB); }
    Out &r() { return c(RB); }
    Out &i(qint64 v)
    {
        b += QByteArray::number(v);
        return *this;
    }
    Out &n(double v)
    {
        if (std::isnan(v))
            b += "nan";
        else
            b += QByteArray::number(std::bit_cast<quint64>(v), 16).rightJustified(16, '0');
        return *this;
    }
    Out &p(QPointF v) { return n(v.x()).c(',').n(v.y()); }
    Out &rect(const QRectF &v) { return n(v.x()).c(',').n(v.y()).c(',').n(v.width()).c(',').n(v.height()); }
    Out &yes(bool v) { return c(v ? '1' : '0'); }
    Out &list(const QStringList &v)
    {
        for (qsizetype k = 0; k < v.size(); ++k) {
            if (k)
                c(',');
            s(v.at(k));
        }
        return *this;
    }
    Out &json(const QJsonObject &o) { return raw(QJsonDocument(o).toJson(QJsonDocument::Compact)); }
    Out &json(const QJsonArray &a) { return raw(QJsonDocument(a).toJson(QJsonDocument::Compact)); }
};

void element(Out &o, const Stroke &e)
{
    o.i(int(e.type)).f().s(e.id).f();
    for (qsizetype k = 0; k < e.points.size(); ++k) {
        if (k)
            o.c(';');
        o.n(e.points.at(k).x).c(',').n(e.points.at(k).y).c(',').n(e.points.at(k).pressure);
    }
    o.f().rect(e.box).f().n(e.angle).f().s(e.color).f().s(e.fill).f().i(int(e.fillStyle)).f().n(e.width).f();
    o.i(int(e.strokeStyle)).f().i(e.roughness).f().i(e.opacity).f().i(e.roundness).f().yes(e.locked).f();
    o.list(e.groupIds).f().list(e.boundIds).f().yes(e.simulatePressure).f().i(int(e.tool)).f();
    o.i(int(e.startArrowhead)).f().i(int(e.endArrowhead)).f().yes(e.elbowed).f().yes(e.polygon).f();
    o.s(e.startBound).f().s(e.endBound).f().s(e.text).f().s(e.originalText).f().n(e.fontSize).f();
    o.i(e.fontFamily).f().i(int(e.textAlign)).f().i(int(e.verticalAlign)).f().n(e.lineHeight).f();
    o.s(e.containerId).f().yes(e.autoResize).f().s(e.fileId).f().yes(e.flipX).f().yes(e.flipY).f();
    o.i(e.seed).f().i(e.version).f().i(e.versionNonce).f().i(e.updated).f().json(e.element);
}

void drawing(Out &o, const Drawing &d)
{
    for (const Stroke &e : d.strokes) {
        element(o, e);
        o.r();
    }
    o.json(d.foreign).f().json(d.appState).f().json(d.files).f().json(d.scene).f();
    o.i(int(d.background)).f().s(d.paper).f().i(int(d.theme));
}

QList<QByteArray> fields(const QByteArray &input, char sep = FB) { return input.split(sep); }

double num(const QByteArray &v) { return v.toDouble(); }

QStringList idList(const QByteArray &v)
{
    if (v.isEmpty())
        return {};
    return QString::fromUtf8(v).split(u',');
}

QSet<QString> idSet(const QByteArray &v)
{
    const QStringList l = idList(v);
    return QSet<QString>(l.begin(), l.end());
}

/// The inputs of mode "scene" so far: other modes name one as "@<its number>" (a smaller fixture).
QList<QByteArray> sceneTable;

QByteArray resolve(const QByteArray &field)
{
    return field.startsWith('@') ? sceneTable.value(field.mid(1).toLongLong()) : field;
}

Drawing sceneOr(const QByteArray &json)
{
    return parseScene(resolve(json)).value_or(Drawing{});
}

/// A field holding bytes: "h" and their hex, "t" and themselves, "s" or "e" and a scene JSON whose
/// SVG or `.excalidraw` file they are (written by the module: the fixture stays small).
QByteArray bytesOf(const QByteArray &field)
{
    const QByteArray rest = resolve(field.mid(1));
    if (field.startsWith('h'))
        return QByteArray::fromHex(rest);
    if (field.startsWith('s'))
        return toSvg(sceneOr(rest));
    if (field.startsWith('e'))
        return writeDrawingFile(DrawingFile{.format = FileFormat::Excalidraw}, sceneOr(rest));
    return rest;
}

/// A stamp with counted random numbers and ids, the same in the Rust test.
EditStamp stamp(qint64 now)
{
    auto random = std::make_shared<quint32>(12345);
    auto ids = std::make_shared<int>(0);
    return EditStamp{.now = now,
                     .random = [random] {
                         *random = *random * 1103515245u + 12345u;
                         return (*random >> 1) | 1u;
                     },
                     .newId = [ids] { return u"n"_s + QString::number(++*ids); }};
}

void path(Out &o, const Path &p)
{
    o.s(pathToSvg(p)).c('|');
    for (const PathOp &op : p) {
        o.i(op.kind).c(':');
        if (op.kind != PathOp::Close) // (its points are unused)
            o.p(op.a);
        if (op.kind == PathOp::Quad || op.kind == PathOp::Cubic)
            o.c(':').p(op.b);
        if (op.kind == PathOp::Cubic)
            o.c(':').p(op.c);
        o.c(' ');
    }
}

void polylines(Out &o, const QList<QList<QPointF>> &lines)
{
    for (const QList<QPointF> &line : lines) {
        for (const QPointF q : line)
            o.p(q).c(' ');
        o.c('/');
    }
}

void shape(Out &o, const ElementShape &sh)
{
    path(o, sh.area);
    o.f();
    for (const QLineF &l : sh.hatch)
        o.p(l.p1()).c('-').p(l.p2()).c(' ');
    o.f().n(sh.hatchWidth).f();
    path(o, sh.ink);
    o.f();
    path(o, sh.outline);
    o.f();
    for (qsizetype k = 0; k < sh.heads.size(); ++k) {
        path(o, sh.heads.at(k));
        o.yes(sh.headFilled.value(k)).c('#');
    }
    o.f().rect(sh.bounds);
}

QList<QPointF> pointList(const QByteArray &v)
{
    QList<QPointF> out;
    for (const QByteArray &p : v.split(';')) {
        if (p.isEmpty())
            continue;
        const QList<QByteArray> c = p.split(',');
        out.append(QPointF(num(c.value(0)), num(c.value(1))));
    }
    return out;
}

void diff(Out &o, const ElementDiff &d)
{
    for (const auto &[k, e] : d.removed) {
        o.i(k).c('@');
        element(o, e);
        o.r();
    }
    o.f();
    for (const auto &[k, e] : d.added) {
        o.i(k).c('@');
        element(o, e);
        o.r();
    }
    o.f();
    for (const auto &[a, e] : d.changed) {
        element(o, a);
        o.c('>');
        element(o, e);
        o.r();
    }
    o.f().list(d.orderBefore).f().list(d.orderAfter).f().yes(d.isEmpty());
}

void props(Out &o, const Drawing &d, const QSet<QString> &ids)
{
    for (const Stroke &e : d.strokes) {
        const qsizetype at = indexOfElement(d, e.id);
        o.i(at).c(' ').yes(isLocked(d, e)).s(editableText(e)).c(' ').yes(holdsLabel(e)).c(' ');
        o.n(labelMaxWidth(e)).c(' ').p(labelCenter(e)).c(' ').yes(hasFill(e)).yes(hasThickness(e)).yes(hasDashes(e));
        o.yes(canRound(e)).yes(hasHeads(e)).c(' ').i(thicknessOf(e));
        for (int t = 0; t <= 4; ++t)
            o.c(' ').n(thicknessWidth(e, t));
        o.c(' ').s(mergeKey(e)).r();
    }
    o.i(arrangeUnits(d, ids)).f().yes(canGroup(d, ids)).f().yes(canUngroup(d, ids)).f().i(indexOfElement(d, u"nope"));
}

/// The edits of mode "edit" and "exmd": one op's arguments (joined by U+001D); what it answers.
void edit(Out &o, Drawing &d, const QList<QByteArray> &a, const EditStamp &s, const TextMetrics &m,
          QList<Stroke> &snapshot)
{
    const QByteArray op = a.value(0);
    o.raw(op).c(':');
    if (op == "move") {
        moveElements(d, idSet(a.value(1)), QPointF(num(a.value(2)), num(a.value(3))), s);
    } else if (op == "dup") {
        o.list(duplicateElements(d, idList(a.value(1)), QPointF(num(a.value(2)), num(a.value(3))), s));
    } else if (op == "del") {
        deleteElements(d, idSet(a.value(1)), s);
    } else if (op == "recolor") {
        recolorElements(d, idSet(a.value(1)), QString::fromUtf8(a.value(2)), s);
    } else if (op == "reorder") {
        reorderElements(d, idSet(a.value(1)), Reorder(a.value(2).toInt()), s);
    } else if (op == "shape" || op == "poly") {
        const ShapeStyle st{.color = QString::fromUtf8(a.value(7)), .width = num(a.value(8)), .rounded = a.value(9) == "1"};
        const QPointF from(num(a.value(2)), num(a.value(3)));
        const QPointF to(num(a.value(4)), num(a.value(5)));
        const bool constrain = a.value(6) == "1";
        Stroke e = op == "shape" ? newShape(ElementType(a.value(1).toInt()), from, to, constrain, st, s)
                                 : newPolygon(PolygonKind(a.value(1).toInt()), from, to, constrain, st, s);
        element(o, e);
        d.strokes.append(e);
    } else if (op == "text") {
        const TextStyle st{.color = QString::fromUtf8(a.value(4)), .fontSize = num(a.value(5)),
                           .fontFamily = a.value(6).toInt()};
        Stroke e = newText(QPointF(num(a.value(1)), num(a.value(2))), QString::fromUtf8(a.value(3)), st, m, s);
        element(o, e);
        d.strokes.append(e);
    } else if (op == "settext") {
        setText(d, QString::fromUtf8(a.value(1)), QString::fromUtf8(a.value(2)), m, s);
    } else if (op == "label") {
        const TextStyle st{.color = QString::fromUtf8(a.value(3)), .fontSize = num(a.value(4)),
                           .fontFamily = a.value(5).toInt()};
        o.s(addLabel(d, QString::fromUtf8(a.value(1)), QString::fromUtf8(a.value(2)), st, m, s));
    } else if (op == "frame") {
        o.rect(resizedFrame(QRectF(num(a.value(1)), num(a.value(2)), num(a.value(3)), num(a.value(4))),
                            Handle(a.value(5).toInt()), QPointF(num(a.value(6)), num(a.value(7))), a.value(8) == "1",
                            num(a.value(9))));
    } else if (op == "resize") {
        resizeElements(d, idSet(a.value(1)), QRectF(num(a.value(2)), num(a.value(3)), num(a.value(4)), num(a.value(5))),
                       QRectF(num(a.value(6)), num(a.value(7)), num(a.value(8)), num(a.value(9))), num(a.value(10)), m,
                       s);
    } else if (op == "rotate") {
        rotateElements(d, idSet(a.value(1)), QPointF(num(a.value(2)), num(a.value(3))), num(a.value(4)), s);
    } else if (op == "flip") {
        flipElements(d, idSet(a.value(1)), Flip(a.value(2).toInt()), QPointF(num(a.value(3)), num(a.value(4))), s);
    } else if (op == "style") {
        const int mask = a.value(2).toInt();
        ElementStyle st;
        if (mask & 1)
            st.fill = QString::fromUtf8(a.value(3));
        if (mask & 2)
            st.fillStyle = FillStyle(a.value(4).toInt());
        if (mask & 4)
            st.thickness = a.value(5).toInt();
        if (mask & 8)
            st.strokeStyle = StrokeStyle(a.value(6).toInt());
        if (mask & 16)
            st.opacity = a.value(7).toInt();
        if (mask & 32)
            st.rounded = a.value(8) == "1";
        if (mask & 64)
            st.fontSize = num(a.value(9));
        if (mask & 128)
            st.startArrowhead = Arrowhead(a.value(10).toInt());
        if (mask & 256)
            st.endArrowhead = Arrowhead(a.value(11).toInt());
        styleElements(d, idSet(a.value(1)), st, m, s);
    } else if (op == "group") {
        o.s(groupElements(d, idSet(a.value(1)), s));
    } else if (op == "ungroup") {
        ungroupElements(d, idSet(a.value(1)), s);
    } else if (op == "align") {
        alignElements(d, idSet(a.value(1)), Align(a.value(2).toInt()), s);
    } else if (op == "distribute") {
        distributeElements(d, idSet(a.value(1)), Distribute(a.value(2).toInt()), s);
    } else if (op == "closure") {
        o.list(selectionClosure(d, idList(a.value(1))));
    } else if (op == "props") {
        props(o, d, idSet(a.value(1)));
    } else if (op == "wrap") {
        o.s(wrapText(QString::fromUtf8(a.value(1)), num(a.value(2)), a.value(3).toInt(), num(a.value(4)), m));
    } else if (op == "measure") {
        const QSizeF z = measureText(QString::fromUtf8(a.value(1)), a.value(2).toInt(), num(a.value(3)), num(a.value(4)), m);
        o.n(z.width()).c(',').n(z.height());
    } else if (op == "diff") {
        const ElementDiff df = diffElements(snapshot, d.strokes);
        diff(o, df);
        QList<Stroke> back = d.strokes;
        applyDiff(back, df, false);
        Drawing b = d;
        b.strokes = back;
        o.f().raw(sceneJson(b));
        QList<Stroke> forth = snapshot;
        applyDiff(forth, df, true);
        b.strokes = forth;
        o.f().raw(sceneJson(b));
        QList<Stroke> restamped = d.strokes;
        applyDiff(restamped, df, false, &s);
        b.strokes = restamped;
        o.f().raw(sceneJson(b));
        if (a.value(1) == "1") // undo: the drawing goes back (restamped)
            d.strokes = restamped;
        snapshot = d.strokes;
    } else {
        o.s(u"?"_s);
    }
}

QByteArray newAnswer(const QByteArray &mode, const QByteArray &input)
{
    Out o;
    const QList<QByteArray> f = fields(input);
    if (mode == "scene") { // scene JSON
        const QByteArray json = f.value(0);
        const std::optional<QJsonObject> root = sceneRoot(json);
        o.yes(root.has_value()).f();
        if (root) {
            for (const QJsonArray items = root->value(u"elements"_s).toArray(); const auto &item : items) {
                const std::optional<Stroke> e = elementFromJson(item.toObject());
                if (e)
                    element(o, *e);
                else
                    o.c('-');
                o.r();
            }
        }
        o.f();
        const std::optional<Drawing> d = parseScene(json);
        if (!d)
            return o.c('-').b;
        drawing(o, *d);
        const QByteArray written = sceneJson(*d);
        o.f().raw(written).f().n(bounds(*d).x()).c(',').rect(bounds(*d)).f().yes(editable(*d)).f();
        const std::optional<Drawing> again = parseScene(written);
        o.raw(again ? sceneJson(*again) : "-").f();
        // Every element changed: written from the model.
        Drawing changed = *d;
        for (Stroke &e : changed.strokes) {
            e.version = e.version < INT_MAX ? e.version + 1 : 1;
            e.versionNonce = 77;
            e.updated = 1700000000000;
        }
        o.raw(sceneJson(changed)).f();
        // Made in Brulion: from Excalidraw's template.
        Drawing fresh = *d;
        for (Stroke &e : fresh.strokes)
            e.element = {};
        o.raw(sceneJson(fresh)).f();
        for (Stroke e : d->strokes) {
            o.json(strokeElement(e)).c(' ');
            normalizeStroke(e);
            element(o, e);
            o.r();
        }
        o.f().raw(encodePayload(written));
        const std::optional<QByteArray> back = decodePayload(encodePayload(written), 2);
        o.f().yes(back && *back == written);
        return o.b;
    }
    if (mode == "payload") { // base64, version; or an SVG
        const std::optional<QByteArray> back = decodePayload(bytesOf(f.value(0)), f.value(1).toInt());
        o.raw(back ? *back : QByteArray("-")).f();
        bool corrupt = false;
        const std::optional<QByteArray> svg = svgPayload(bytesOf(f.value(0)), &corrupt);
        o.raw(svg ? *svg : QByteArray("-")).f().yes(corrupt).f().yes(looksLikeExcalidrawSvg(bytesOf(f.value(0))));
        const std::optional<QByteArray> inflated = inflate(bytesOf(f.value(0)), 1000);
        o.f().raw(inflated ? inflated->toHex() : QByteArray("-")).f().raw(deflate(bytesOf(f.value(0))).toHex());
        return o.b;
    }
    if (mode == "svg") { // scene JSON, the pictures' replacement (a data URL)
        Drawing d = sceneOr(f.value(0));
        const QString picture = QString::fromUtf8(f.value(1));
        SvgOptions options;
        for (const Stroke &e : d.strokes) {
            if (!e.fileId.isEmpty())
                options.pictureImages.insert(e.fileId, picture);
        }
        o.rect(pictureRect(d)).f();
        for (const PaperTheme theme : {PaperTheme::Light, PaperTheme::Dark, PaperTheme::Auto}) {
            d.theme = theme;
            o.raw(toSvg(d)).f().raw(toSvg(d, options)).f();
        }
        const Drawing preview = previewDrawing(d);
        o.raw(toSvg(preview)).f();
        for (const Stroke &e : d.strokes)
            o.s(safeColor(e.color, u"#000"_s)).c(' ').s(safeDataUrl(d.files, e.fileId)).c(' ').s(fontFamilyCss(e.fontFamily)).yes(isMonospaceFamily(e.fontFamily)).r();
        o.s(safeImageDataUrl(picture));
        return o.b;
    }
    if (mode == "file") { // file bytes (hex), now
        const QByteArray bytes = bytesOf(f.value(0));
        const qint64 now = f.value(1).toLongLong();
        ReadError error = ReadError::None;
        const std::optional<DrawingFile> file = readDrawingFile(bytes, &error);
        ReadError error2 = ReadError::None;
        const std::optional<Drawing> plain = readDrawing(bytes, &error2);
        o.i(int(error)).f().i(int(error2)).f().yes(plain.has_value()).f();
        for (const QString &path : {u"a.svg"_s, u"A.SVG"_s, u"a.excalidraw"_s, u"a.excalidraw.md"_s, u"a.MD"_s, u"a.png"_s})
            o.yes(looksLikeDrawingFile(path, bytes.left(HeadBytes)));
        o.f().yes(looksLikeExcalidrawMarkdown(bytes.left(HeadBytes))).yes(looksLikeExcalidrawJson(bytes.left(HeadBytes)));
        o.f();
        for (const EmbeddedFile &e : embeddedFiles(bytes))
            o.s(e.fileId).c('=').s(e.link).r();
        o.f();
        if (!file)
            return o.c('-').b;
        o.s(formatName(file->format)).f().yes(file->writable).f().yes(bool(file->markdown)).f();
        drawing(o, file->drawing);
        o.f().raw(writeDrawingFile(*file, file->drawing, now)).f().yes(readsBack(*file, file->drawing, now)).f();
        o.raw(markdownAroundScene(*file)).f();
        drawing(o, previewDrawing(file->drawing));
        o.f().raw(stringifyJson(sceneObject(file->drawing), "\t")).f().raw(stringifyJson(sceneObject(file->drawing), "  "));
        // Written again after an edit of every element (moved by one unit).
        Drawing moved = file->drawing;
        QSet<QString> all;
        for (const Stroke &e : moved.strokes)
            all.insert(e.id);
        moveElements(moved, all, QPointF(1, -1), stamp(now));
        o.f().raw(writeDrawingFile(*file, moved, now));
        return o.b;
    }
    if (mode == "geometry") { // scene JSON, points "x,y;…", tolerance, lasso, segment, hatch limit
        const Drawing d = sceneOr(f.value(0));
        const QList<QPointF> points = pointList(f.value(1));
        const double tolerance = num(f.value(2));
        const QList<QPointF> lasso = pointList(f.value(3));
        const QList<QPointF> segment = pointList(f.value(4));
        const qsizetype hatch = f.value(5).toLongLong();
        for (const Stroke &e : d.strokes) {
            const ElementShape a = elementShape(e);
            shape(o, a);
            o.f();
            shape(o, elementShape(e, false));
            o.f();
            shape(o, elementShape(e, true, hatch));
            o.f().rect(elementBounds(e)).f().p(elementCenter(e)).f().rect(pointsRect(e.points)).f();
            for (const double v : dashPattern(e))
                o.n(v).c(' ');
            o.f().n(cornerRadius(e)).f();
            polylines(o, flatten(a.outline));
            o.f();
            polylines(o, flatten(a.area, 2));
            o.f();
            polylines(o, flatten(a.ink, 0.1));
            o.f();
            for (const TextLine &l : textLines(e))
                o.s(l.text).c('@').p(l.baseline).c(' ');
            o.f().p(labelCenter(e)).f().n(labelMaxWidth(e)).f();
            for (const QPointF q : lassoSamples(e))
                o.p(q).c(' ');
            o.f();
            for (const QPointF q : points)
                o.yes(hitTest(e, q, tolerance));
            o.f();
            for (qsizetype k = 0; k + 1 < segment.size(); ++k)
                o.yes(touchesSegment(e, segment.at(k), segment.at(k + 1), tolerance));
            o.f().yes(lassoSelects(e, lasso)).f().s(pathToSvg(a.outline, 3.5, -7.25)).f();
            o.p(rotatePoint(e.box.topLeft(), elementCenter(e), e.angle)).r();
        }
        return o.b;
    }
    if (mode == "geo") { // head, tip, from, width; a, b, c, d; p and a polygon; tolerance
        const QList<QPointF> p = pointList(f.value(1));
        bool filled = false;
        const Path head = arrowhead(Arrowhead(f.value(0).toInt()), p.value(0), p.value(1), num(f.value(2)), &filled);
        path(o, head);
        o.f().yes(filled).f();
        polylines(o, flatten(head, num(f.value(3))));
        o.f().n(segmentDistance(p.value(0), p.value(1), p.value(2), p.value(3))).f();
        const QList<QPointF> polygon = pointList(f.value(4));
        for (const QPointF q : p)
            o.yes(pointInPolygon(q, polygon));
        o.f().p(rotatePoint(p.value(0), p.value(1), num(f.value(2))));
        return o.b;
    }
    if (mode == "edit" || mode == "exmd") { // scene JSON or a file (hex), now, then the ops
        const qint64 now = f.value(1).toLongLong();
        const EditStamp s = stamp(now);
        const TextMetrics m;
        Drawing d;
        std::optional<ExcalidrawMarkdownRead> read;
        if (mode == "edit") {
            d = sceneOr(f.value(0));
        } else {
            ReadError error = ReadError::None;
            read = readExcalidrawMarkdown(bytesOf(f.value(0)), &error);
            o.i(int(error)).f();
            if (!read)
                return o.c('-').b;
            const ExcalidrawMarkdown &l = read->layout;
            o.i(int(l.encoding)).f().i(l.sceneFrom).f().i(l.sceneTo).f().raw(l.eol).f();
            for (const auto &t : l.textEntries)
                o.s(t.id).c(',').i(t.from).c(',').i(t.to).c(',').i(t.end).c(' ');
            o.f().json(l.tombstones).f().json(l.elements).f();
            d = read->drawing;
            drawing(o, d);
            o.f();
        }
        QList<Stroke> snapshot = d.strokes;
        for (qsizetype k = 2; k < f.size(); ++k) {
            edit(o, d, f.at(k).split(GB), s, m, snapshot);
            o.f().raw(sceneJson(d)).r();
            if (read && read->layout.encoding != ExcalidrawMarkdown::Encoding::Legacy)
                o.raw(writeExcalidrawMarkdown(read->layout, d, now + k)).r();
        }
        o.f();
        drawing(o, d);
        if (read && read->layout.encoding != ExcalidrawMarkdown::Encoding::Legacy) {
            const QByteArray written = writeExcalidrawMarkdown(read->layout, d, now);
            o.f().raw(written).f();
            const std::optional<ExcalidrawMarkdownRead> again = readExcalidrawMarkdown(written);
            if (again) {
                drawing(o, again->drawing);
                for (const auto &t : again->layout.textEntries)
                    o.s(t.id).c(',').i(t.from).c(',').i(t.to).c(',').i(t.end).c(' ');
            } else {
                o.c('-');
            }
        }
        return o.b;
    }
    if (mode == "merge") { // base JSON ("" none known), ours, theirs
        const std::optional<Drawing> base = parseScene(f.value(0));
        const Drawing ours = sceneOr(f.value(1));
        const Drawing theirs = sceneOr(f.value(2));
        const MergeBase b = base ? mergeBase(*base) : MergeBase{};
        const Drawing merged = merge(b, ours, theirs);
        drawing(o, merged);
        o.f().raw(sceneJson(merged)).f();
        const MergeCounts c = mergeCounts(ours, theirs, merged);
        o.i(c.ours).c(',').i(c.theirs).c(',').i(c.common).c(',').i(c.onlyOurs).c(',').i(c.onlyTheirs).c(',').i(c.merged).f();
        o.yes(sameDrawing(ours, theirs)).yes(sameDrawing(merged, theirs)).yes(sameDrawing(merged, ours));
        o.yes(containsDrawing(merged, ours)).yes(containsDrawing(merged, theirs)).yes(containsDrawing(ours, theirs));
        o.yes(containsDrawing(theirs, ours)).f();
        for (const Drawing *d : {&ours, &theirs, &merged}) {
            for (const Stroke &e : d->strokes)
                o.s(mergeKey(e)).c(' ');
            o.c('/');
        }
        // Merged the other way round, and with ours as the base.
        o.f().raw(sceneJson(merge(b, theirs, ours))).f().raw(sceneJson(merge(mergeBase(ours), ours, theirs)));
        return o.b;
    }
    if (mode == "mergefiles") { // base, local, remote (hex), now
        const QByteArray base = bytesOf(f.value(0));
        const QByteArray local = bytesOf(f.value(1));
        const QByteArray remote = bytesOf(f.value(2));
        const qint64 now = f.value(3).toLongLong();
        const std::optional<QByteArray> merged = mergeDrawingFiles(base, local, remote, now);
        o.raw(merged ? *merged : QByteArray("-")).f();
        const std::optional<DrawingFile> l = readDrawingFile(local);
        const std::optional<DrawingFile> r = readDrawingFile(remote);
        if (l && r)
            o.yes(keepsMarkdownOf(*l, *r)).yes(keepsMarkdownOf(*r, *l)).f().raw(markdownAroundScene(*l)).f().raw(markdownAroundScene(*r));
        return o.b;
    }
    if (mode == "clipboard") { // scene JSON, ids, x, y, another clipboard text (hex)
        const Drawing d = sceneOr(f.value(0));
        const QStringList ids = idList(f.value(1));
        const QPointF at(num(f.value(2)), num(f.value(3)));
        const QByteArray copied = clipboardJson(d, ids);
        o.raw(copied).f();
        for (const QByteArray &text : {copied, bytesOf(f.value(4))}) {
            const std::optional<ClipboardContent> c = parseClipboard(text);
            if (!c) {
                o.c('-').f();
                continue;
            }
            for (const Stroke &e : c->elements) {
                element(o, e);
                o.r();
            }
            o.json(c->files).c(' ').i(c->skipped).f();
            Drawing into = d;
            o.list(pasteElements(into, *c, at, stamp(1700000000000))).f().raw(sceneJson(into)).f();
            drawing(o, into);
            o.f();
        }
        return o.b;
    }
    if (mode == "backdrop") { // scene JSON, bytes (hex), mime, w, h, path, page
        const Drawing d = sceneOr(f.value(0));
        const BackdropImage image{.bytes = bytesOf(f.value(1)), .mimeType = QString::fromUtf8(f.value(2)),
                                  .pixels = QSize(f.value(3).toInt(), f.value(4).toInt())};
        const BackdropSource source{.path = QString::fromUtf8(f.value(5)), .page = f.value(6).toInt()};
        o.i(backdropIndex(d)).f();
        const std::optional<BackdropSource> was = backdropSource(d);
        if (was)
            o.s(was->path).c('#').i(was->page);
        else
            o.c('-');
        const QSizeF size = backdropSceneSize(image.pixels);
        o.f().n(size.width()).c(',').n(size.height()).f().s(fileIdOf(image.bytes)).f().s(dataUrl(image)).f();
        o.yes(validBackdropImage(image)).f();
        Drawing set = d;
        o.yes(setBackdrop(set, image, source, stamp(1700000000000))).f().raw(sceneJson(set)).f();
        drawing(o, set);
        const std::optional<BackdropSource> now = backdropSource(set);
        o.f().s(now ? now->path + u'#' + QString::number(now->page) : u"-"_s).f();
        Drawing removed = d;
        o.yes(removeBackdrop(removed)).f().raw(sceneJson(removed)).f();
        o.yes(removeBackdrop(set)).f().raw(sceneJson(set)).f();
        const std::optional<Drawing> fresh = newDrawingOnBackdrop(image, source, stamp(1700000000001));
        if (fresh) {
            drawing(o, *fresh);
            o.f().raw(sceneJson(*fresh));
        } else {
            o.c('-');
        }
        return o.b;
    }
    if (mode == "pages") { // text, count, limit, a list "1,2,3"
        const QList<int> pages = parsePageRanges(QString::fromUtf8(f.value(0)), f.value(1).toInt(), f.value(2).toInt());
        for (const int p : pages)
            o.i(p).c(',');
        o.f().s(formatPageRanges(pages)).f();
        QList<int> given;
        for (const QByteArray &p : f.value(3).split(','))
            if (!p.isEmpty())
                given.append(p.toInt());
        o.s(formatPageRanges(given)).f();
        for (const int p : parsePageRanges(formatPageRanges(given), 1000000, 1000000))
            o.i(p).c(',');
        return o.b;
    }
    // Helpers of generate.py (files made of its scenes; not in the fixture).
    if (mode == "mksvg")
        return toSvg(sceneOr(f.value(0)));
    if (mode == "mkexc")
        return writeDrawingFile(DrawingFile{.format = FileFormat::Excalidraw}, sceneOr(f.value(0)));
    if (mode == "lzc")
        return lzstring::compressToBase64(QString::fromUtf8(f.value(0))).toUtf8();
    if (mode == "svgscene")
        return svgPayload(QByteArray::fromHex(f.value(0))).value_or(QByteArray());
    if (mode == "stringify") { // JSON (hex)
        const QJsonDocument doc = QJsonDocument::fromJson(bytesOf(f.value(0)));
        const QJsonValue v = doc.isArray() ? QJsonValue(doc.array()) : QJsonValue(doc.object());
        o.raw(stringifyJson(v, "\t")).f().raw(stringifyJson(v, "  ")).f().raw(stringifyJson(v, ""));
        return o.b;
    }
    return "?";
}

} // namespace

int main()
{
    std::string line;
    while (std::getline(std::cin, line)) {
        const auto space = line.find(' ');
        const std::string mode = line.substr(0, space);
        const QByteArray input = QByteArray::fromHex(QByteArray::fromStdString(line.substr(space + 1)));
        QByteArray out;
        if (mode == "scene")
            sceneTable.append(input);
        if (mode == "outline" || mode == "number" || mode == "lz" || mode == "lzd" || mode == "color")
            out = answer(QString::fromStdString(mode), input).toUtf8();
        else
            out = newAnswer(QByteArray::fromStdString(mode), input);
        std::cout << out.toHex().constData() << '\n';
    }
    return 0;
}
