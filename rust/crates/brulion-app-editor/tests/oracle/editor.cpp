// The C++ PageController + FakeEditorHost for the Rust port's differential test of edit scripts
// (tests/oracle/editor.py generates them, tests/editor_oracle.rs replays them). Build from the
// root of a checkout whose build-clang has the editor's libraries (inside `nix develop`):
//   L=build-clang/src
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core Qt6Gui) -I src/core -I src/app/editor -I src/platform \
//       rust/crates/brulion-app-editor/tests/oracle/editor.cpp \
//       -Wl,--start-group $L/app/editor/libbrulion_editor_model.a $L/app/editor/libbrulion_editorhost.a \
//       $L/platform/libbrulion_platform.a $L/core/*/libbrulion_core_*.a -Wl,--end-group \
//       -o editor-oracle $(pkg-config --libs Qt6Core Qt6Gui Qt6Network) (+ what the linker asks for)
// Run with TZ=UTC QT_QPA_PLATFORM=offscreen and fresh HOME/XDG dirs. Each stdin line is one
// script: the hex of its UTF-8, operations joined by U+001E, an operation's fields by U+001F (the
// first operation is the page's content). Each output line is one script's answer: the hex of the
// UTF-8 of every step's dump (after the load, then after each operation) joined by U+001D.
//
// Positions in operations are character counts (Unicode scalar values) into the row's edit text at
// that moment; each side converts them to its own units (here UTF-16). A dump (fields by U+001F,
// rows by U+001E, see dump()) prints positions in UTF-16 units; the Rust converts its byte
// offsets and compares, so the mapping between the two is tested at every step (the caret only
// while a row is edited: a caret left from an edited row names no text).
//
// Operations (r: a row, k: a character position, -1 for none):
//   e r k       startEditing          s          stopEditing
//   t r k n s   type: n characters at k of row r's edit text replaced by s, the caret after s
//   S r k       split                 B r        mergeWithPrevious     D r     mergeNext
//   L r         leaveList             T r        toggleList
//   > r         indent                < r        outdent               ^ r     moveUp     v r  moveDown
//   x r         toggleTask            c r        cycleTask             X r st  setTaskStatus
//   d r         deleteBlock           i r s      insertBlockAfter      a       appendEmptyBlock
//   z r         zoomInto              Z          zoomOut               f r     toggleFold  F b foldAll
//   u           undo                  U          redo
//   m s         setMode               w s        another program writes the file
//   W           save                  o b        setSourceMode         O s     setSourceText
//   r a b       selectRange           C          clearSelection
//   k r k s     insertToken           g r a b s  replaceRange
//   M r s       insertMarkdown
#include "blocklistmodel.h"
#include "blocktext.h"
#include "fakeeditorhost.h"
#include "pagecontroller.h"

#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QStringDecoder>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::editor;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);
const QChar G(0x1d);
const QString Path = u"Notatki/Strona.md"_s;

QString fromHex(const std::string &hex)
{
    // (QString::fromUtf8() drops a leading byte order mark: a page may start with one.)
    QStringDecoder decoder(QStringDecoder::Utf8, QStringDecoder::Flag::Stateless | QStringDecoder::Flag::ConvertInitialBom);
    return decoder(QByteArray::fromHex(QByteArray::fromStdString(hex)));
}

/// UTF-16 offset of the `k`-th character of `text` (clamped; -1 stays -1).
int unitsOf(const QString &text, int k)
{
    if (k < 0)
        return -1;
    int at = 0;
    for (int c = 0; c < k && at < text.size(); ++c)
        at += text[at].isHighSurrogate() && at + 1 < text.size() && text[at + 1].isLowSurrogate() ? 2 : 1;
    return at;
}

struct Recorder {
    QStringList events;
    bool on = false;
    void add(const QString &e)
    {
        if (on)
            events.append(e);
    }
};

QString roleList(const QAbstractItemModel *model, const QList<int> &roles)
{
    if (roles.isEmpty())
        return u"*"_s;
    const QHash<int, QByteArray> names = model->roleNames();
    QStringList out;
    for (const int r : roles)
        out.append(QString::fromLatin1(r == Qt::DisplayRole ? QByteArray("display") : names.value(r)));
    std::ranges::sort(out);
    return out.join(u',');
}

QString b(bool v)
{
    return v ? u"1"_s : u"0"_s;
}

// Nested values of a row's roles: items by U+001C, an item's fields by U+001B, a field's list by
// U+001A.
const QChar I(0x1c);
const QChar J(0x1b);
const QChar K(0x1a);

QString fields(const QVariantMap &m, const QStringList &keys)
{
    QStringList out;
    for (const QString &k : keys) {
        const QVariant v = m.value(k);
        if (v.typeId() == QMetaType::Bool)
            out.append(b(v.toBool()));
        else if (v.typeId() == QMetaType::QStringList || v.typeId() == QMetaType::QVariantList)
            out.append(v.toStringList().join(K));
        else
            out.append(v.toString());
    }
    return out.join(J);
}

QString items(const QVariant &list, const QStringList &keys)
{
    QStringList out;
    for (const QVariant &v : list.toList())
        out.append(fields(v.toMap(), keys));
    return out.join(I);
}

QString tableOf(const QVariantMap &t)
{
    if (t.isEmpty())
        return {};
    QStringList rows;
    for (const QVariant &row : t.value(u"rows"_s).toList()) {
        QStringList cells;
        for (const QVariant &cell : row.toList())
            cells.append(fields(cell.toMap(), {u"text"_s, u"display"_s, u"html"_s, u"plain"_s, u"error"_s, u"formula"_s})
                                 .replace(J, K));
        rows.append(cells.join(J));
    }
    QStringList shown;
    for (const QVariant &v : t.value(u"shown"_s).toList())
        shown.append(b(v.toBool()));
    return QStringList{t.value(u"header"_s).toStringList().join(K),
                       t.value(u"headerHtml"_s).toStringList().join(K),
                       t.value(u"headerLines"_s).toString(),
                       t.value(u"aligns"_s).toStringList().join(K),
                       rows.join(J),
                       t.value(u"filters"_s).toStringList().join(K),
                       b(t.value(u"filtering"_s).toBool()),
                       shown.join(K),
                       t.value(u"shownCount"_s).toString()}
            .join(I);
}

QString dump(PageController &page, FakeEditorHost &host, Recorder &rec)
{
    BlockListModel *m = page.blocks();
    const QHash<int, QByteArray> names = m->roleNames();
    const auto role = [&](int row, const char *name) { return m->data(m->index(row), names.key(name)); };
    QStringList head{page.text(),
                     host.file(Path),
                     QString::number(page.editingRow()),
                     page.editingRow() >= 0 ? QString::number(page.cursorPosition()) : u"x"_s,
                     QString::number(page.selectedRow()),
                     QString::number(page.selectionAnchorRow()),
                     QString::number(page.selectionCount()),
                     QString::number(page.selectionFirstRow()),
                     QString::number(page.selectionLastRow()),
                     QString::number(page.zoomBlock()),
                     b(page.canUndo()),
                     b(page.canRedo()),
                     b(page.dirty()),
                     page.mode(),
                     QString::number(page.titleRow()),
                     b(page.sourceMode()),
                     page.sourceText(),
                     QString::number(m->visibleCount())};
    QStringList folds;
    for (const QVariant &v : page.foldState())
        folds.append(QString::number(v.toInt()));
    head.append(folds.join(u','));
    head.append(rec.events.join(u';'));
    QStringList rows{head.join(F)};
    for (int r = 0; r < m->rowCount(); ++r) {
        QStringList f{role(r, "raw").toString(),          role(r, "editText").toString(),
                      role(r, "editOffset").toString(),   role(r, "depth").toString(),
                      role(r, "docDepth").toString(),     role(r, "kind").toString(),
                      role(r, "view").toString(),         role(r, "headingLevel").toString(),
                      role(r, "lang").toString(),         b(role(r, "hasChildren").toBool()),
                      b(role(r, "collapsed").toBool()),   b(role(r, "visible").toBool()),
                      role(r, "taskStatus").toString(),   b(role(r, "taskDated").toBool()),
                      role(r, "blockId").toString(),      b(role(r, "isEditing").toBool()),
                      b(role(r, "isSelected").toBool()),  b(role(r, "isZoomRoot").toBool()),
                      role(r, "calloutType").toString(),  b(role(r, "calloutFolded").toBool()),
                      role(r, "line").toString(),         role(r, "plainText").toString(),
                      role(r, "listMarker").toString(),   role(r, "prevKind").toString(),
                      b(role(r, "noteModeOnly").toBool()), role(r, "selectionEdge").toString(),
                      role(r, "html").toString()};
        f.append(items(role(r, "calcResults"), {u"line"_s, u"value"_s, u"error"_s, u"assigned"_s, u"label"_s}));
        f.append(tableOf(role(r, "tableData").toMap()));
        f.append(items(role(r, "properties"), {u"key"_s, u"value"_s, u"type"_s, u"source"_s, u"items"_s, u"empty"_s,
                                               u"editable"_s, u"multiline"_s, u"linkDate"_s, u"html"_s, u"itemsHtml"_s}));
        const QVariantMap info = role(r, "propertiesInfo").toMap();
        f.append(info.isEmpty() ? QString() : fields(info, {u"source"_s, u"editable"_s, u"problem"_s, u"canAdd"_s}));
        const QVariantMap query = role(r, "query").toMap();
        f.append(query.isEmpty() ? QString()
                                 : QStringList{query.value(u"source"_s).toString(),
                                               items(query.value(u"filters"_s), {u"key"_s, u"value"_s, u"negated"_s}),
                                               query.value(u"terms"_s).toStringList().join(K),
                                               query.value(u"view"_s).toString()}
                                           .join(J));
        f.append(items(role(r, "marginTicks"), {u"kind"_s, u"label"_s, u"description"_s, u"link"_s, u"alarm"_s}));
        f.append(b(role(r, "onlyEmbeds").toBool()));
        f.append(items(role(r, "embeds"), {u"target"_s, u"alt"_s, u"image"_s, u"name"_s, u"path"_s, u"drawing"_s,
                                           u"width"_s, u"height"_s}));
        rows.append(f.join(F));
    }
    return rows.join(R);
}

void run(const QStringList &ops)
{
    FakeEditorHost host;
    host.setFile(Path, ops.value(0));
    host.setFile(u"Inna.md"_s, u"- Blok z innej strony #inne ^inny1\n- Drugi blok\n"_s);
    PageController page;
    page.setNow(u"2026-10-15 10:00"_s);
    page.setSaveDelay(0);
    Recorder rec;
    BlockListModel *m = page.blocks();
    QObject::connect(m, &QAbstractItemModel::modelReset, [&] { rec.add(u"X"_s); });
    QObject::connect(m, &QAbstractItemModel::rowsInserted, [&](const QModelIndex &, int a, int z) {
        rec.add(u"I%1-%2"_s.arg(a).arg(z));
    });
    QObject::connect(m, &QAbstractItemModel::rowsRemoved, [&](const QModelIndex &, int a, int z) {
        rec.add(u"R%1-%2"_s.arg(a).arg(z));
    });
    QObject::connect(m, &QAbstractItemModel::rowsMoved,
                     [&](const QModelIndex &, int a, int z, const QModelIndex &, int d) {
                         rec.add(u"M%1-%2>%3"_s.arg(a).arg(z).arg(d));
                     });
    QObject::connect(m, &QAbstractItemModel::dataChanged,
                     [&](const QModelIndex &a, const QModelIndex &z, const QList<int> &roles) {
                         rec.add(u"C%1-%2:%3"_s.arg(a.row()).arg(z.row()).arg(roleList(m, roles)));
                     });
    page.setHost(&host);
    page.setPath(Path);
    QCoreApplication::processEvents();
    QStringList steps{dump(page, host, rec)};
    const auto edit = [&](int row) { return m->data(m->index(row), m->roleNames().key("editText")).toString(); };
    for (qsizetype k = 1; k < ops.size(); ++k) {
        const QStringList o = ops[k].split(F);
        const QString op = o.value(0);
        const auto n = [&](int i) { return o.value(i).toInt(); };
        rec.events.clear();
        rec.on = true;
        if (op == u"e") {
            page.startEditing(n(1), unitsOf(edit(n(1)), n(2)));
        } else if (op == u"s") {
            page.stopEditing();
        } else if (op == u"t") {
            const QString text = edit(n(1));
            const int at = unitsOf(text, n(2));
            const int end = unitsOf(text, n(2) + n(3));
            const QString updated = text.left(at) + o.value(4) + text.mid(end);
            page.setEditText(n(1), updated, int(at + o.value(4).size()));
        } else if (op == u"S") {
            page.split(n(1), unitsOf(edit(n(1)), n(2)));
        } else if (op == u"B") {
            page.mergeWithPrevious(n(1));
        } else if (op == u"D") {
            page.mergeNext(n(1));
        } else if (op == u"L") {
            page.leaveList(n(1));
        } else if (op == u"T") {
            page.toggleList(n(1));
        } else if (op == u">") {
            page.indent(n(1));
        } else if (op == u"<") {
            page.outdent(n(1));
        } else if (op == u"^") {
            page.moveUp(n(1));
        } else if (op == u"v") {
            page.moveDown(n(1));
        } else if (op == u"x") {
            page.toggleTask(n(1));
        } else if (op == u"c") {
            page.cycleTask(n(1));
        } else if (op == u"X") {
            page.setTaskStatus(n(1), o.value(2));
        } else if (op == u"d") {
            page.deleteBlock(n(1));
        } else if (op == u"i") {
            page.insertBlockAfter(n(1), o.value(2));
        } else if (op == u"a") {
            page.appendEmptyBlock();
        } else if (op == u"z") {
            page.zoomInto(n(1));
        } else if (op == u"Z") {
            page.zoomOut();
        } else if (op == u"f") {
            page.toggleFold(n(1));
        } else if (op == u"F") {
            page.foldAll(n(1) != 0);
        } else if (op == u"u") {
            page.undo();
        } else if (op == u"U") {
            page.redo();
        } else if (op == u"m") {
            page.setMode(o.value(1));
        } else if (op == u"w") {
            host.externalWrite(Path, o.value(1));
        } else if (op == u"W") {
            page.save();
        } else if (op == u"o") {
            page.setSourceMode(n(1) != 0);
        } else if (op == u"O") {
            page.setSourceText(o.value(1));
        } else if (op == u"r") {
            page.selectRange(n(1), n(2));
        } else if (op == u"C") {
            page.clearSelection();
        } else if (op == u"k") {
            page.insertToken(n(1), unitsOf(edit(n(1)), n(2)), o.value(3));
        } else if (op == u"g") {
            const QString text = edit(n(1));
            page.replaceRange(n(1), unitsOf(text, n(2)), unitsOf(text, n(3)), o.value(4));
        } else if (op == u"M") {
            page.insertMarkdown(n(1), o.value(2));
        }
        rec.on = false;
        // (The host's queued index change: rendered rows follow it, not recorded.)
        QCoreApplication::processEvents();
        steps.append(dump(page, host, rec));
    }
    std::cout << QString(steps.join(G)).toUtf8().toHex().toStdString() << '\n';
}

} // namespace

int main(int argc, char **argv)
{
    QGuiApplication app(argc, argv);
    std::string line;
    while (std::getline(std::cin, line)) {
        run(fromHex(line).split(R));
        std::cout.flush();
    }
    return 0;
}
