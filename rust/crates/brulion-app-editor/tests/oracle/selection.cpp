// The C++ PageController + FakeEditorHost for the Rust port's differential test of the block
// selection and the clipboard: editor.cpp's edit scripts and dumps plus the selection's
// operations below, the clipboard's text, the selected rows and every operation's result in the
// dump (tests/oracle/selection.py generates them, tests/selection_oracle.rs replays them). The
// clipboard is the offscreen platform's (platform::installQtClipboard), cleared before each
// script; the last cut and the last copy are the process's (the Rust: the thread's), so the
// scripts run in the same order on both sides. Build as editor.cpp (+ -I src/platform):
//   L=build-clang/src
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core Qt6Gui) -I src/core -I src/app/editor -I src/platform \
//       rust/crates/brulion-app-editor/tests/oracle/selection.cpp \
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
// The selection's (result in the dump's last head field; positions in it in UTF-16 units):
//   p r         toggleSelected        E r        extendSelectionTo     y n     extendSelection
//   A           selectAll             K b        copySelection         Q       cutSelection
//   Y           deleteSelection       Ti / To    indent / outdentSelection
//   Su / Sd     moveSelectionUp/Down  Sm g d     moveSelectionTo       Sb g d s insertBlocksAt
//   St s        setSelectionTaskStatus           Sc      cycleSelectionTasks
//   R s         replaceSelection      P r a b s  pasteText             Pe r a b s pasteAndEdit
//   V r a b s   the clipboard's text s, pasteClipboard                 Vo s    …, pasteOverSelection
//   Ke r a b c  copyEditText
#include "blocklistmodel.h"
#include "blocktext.h"
#include "fakeeditorhost.h"
#include "pagecontroller.h"
#include "qtclipboard.h"

#include <QAbstractItemModel>
#include <QClipboard>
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

/// UTF-16 position `units` of row `row`'s edit text as a character count (the dump's positions
/// in results: both sides print characters).
QString chars(PageController &page, int row, int units)
{
    if (row < 0 || row >= page.blocks()->rowCount() || units < 0)
        return QString::number(units);
    const QString text = page.blocks()->editTextAt(row).left(units);
    return QString::number(text.toUcs4().size());
}

QString copyResult(const QVariantMap &r)
{
    return QStringList{b(r.value(u"ok"_s).toBool()), r.value(u"reason"_s).toString(),
                       r.value(u"count"_s).toString(),
                       r.contains(u"row"_s) ? r.value(u"row"_s).toString() : u"-"_s}
            .join(u'|');
}

QString dump(PageController &page, FakeEditorHost &host, Recorder &rec, const QString &result)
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
    QStringList selected;
    for (const QVariant &v : page.selectedRows())
        selected.append(QString::number(v.toInt()));
    head.append(selected.join(u','));
    head.append(b(page.selectionPicked()) + b(page.selectionContiguous()));
    head.append(QGuiApplication::clipboard()->text());
    head.append(result);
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
    QGuiApplication::clipboard()->clear();
    page.setHost(&host);
    page.setPath(Path);
    QCoreApplication::processEvents();
    QStringList steps{dump(page, host, rec, QString())};
    const auto edit = [&](int row) { return m->data(m->index(row), m->roleNames().key("editText")).toString(); };
    for (qsizetype k = 1; k < ops.size(); ++k) {
        const QStringList o = ops[k].split(F);
        const QString op = o.value(0);
        const auto n = [&](int i) { return o.value(i).toInt(); };
        rec.events.clear();
        rec.on = true;
        QString result;
        const auto place = [&] { return BlockPlace{n(1), n(2)}; };
        const auto caret = [&](const QVariantMap &r) {
            const int row = r.value(u"row"_s, -1).toInt();
            return QString::number(row) + u'|' + chars(page, row, r.value(u"cursor"_s, -1).toInt());
        };
        if (op == u"p") {
            result = page.toggleSelected(n(1));
        } else if (op == u"E") {
            page.extendSelectionTo(n(1));
        } else if (op == u"y") {
            result = b(page.extendSelection(n(1)));
        } else if (op == u"A") {
            page.selectAll();
        } else if (op == u"K") {
            result = copyResult(page.copySelection(n(1) != 0));
        } else if (op == u"Q") {
            result = copyResult(page.cutSelection());
        } else if (op == u"Y") {
            result = QString::number(page.deleteSelection());
        } else if (op == u"Ti") {
            result = b(page.canIndentSelection()) + b(page.indentSelection());
        } else if (op == u"To") {
            result = b(page.outdentSelection());
        } else if (op == u"Su") {
            result = b(page.moveSelectionUp());
        } else if (op == u"Sd") {
            result = b(page.moveSelectionDown());
        } else if (op == u"Sm") {
            result = b(page.canMoveSelectionTo(place())) + b(page.moveSelectionTo(place()));
        } else if (op == u"Sb") {
            const bool can = page.canInsertBlocksAt(place());
            const markdown::RowRange rows = page.insertBlocksAt(place(), o.value(3));
            result = b(can) + u'|' + QString::number(rows.first) + u'|' + QString::number(rows.count);
        } else if (op == u"St") {
            page.setSelectionTaskStatus(o.value(1));
        } else if (op == u"Sc") {
            page.cycleSelectionTasks();
        } else if (op == u"R" || op == u"Vo") {
            QVariantMap r;
            if (op == u"R") {
                r = page.replaceSelection(o.value(1));
            } else {
                QGuiApplication::clipboard()->setText(o.value(1));
                r = page.pasteOverSelection();
            }
            result = r.value(u"row"_s).toString() + u'|' + r.value(u"count"_s).toString() + u'|'
                     + r.value(u"webPictures"_s).toStringList().join(u' ');
        } else if (op == u"P" || op == u"V" || op == u"Pe") {
            const QString text = edit(n(1));
            const int from = unitsOf(text, n(2));
            const int to = unitsOf(text, n(3));
            if (op == u"P") {
                result = caret(page.pasteText(n(1), from, to, o.value(4)));
            } else if (op == u"Pe") {
                result = QString::number(page.pasteAndEdit(n(1), from, to, o.value(4)));
            } else {
                QGuiApplication::clipboard()->setText(o.value(4));
                const QVariantMap r = page.pasteClipboard(n(1), from, to);
                const int row = r.value(u"row"_s, -1).toInt();
                result = caret(r) + u'|' + r.value(u"pictureUrl"_s).toString() + u'|'
                         + (r.contains(u"pictureFrom"_s) ? chars(page, row, r.value(u"pictureFrom"_s).toInt()) : QString())
                         + u'|'
                         + (r.contains(u"pictureTo"_s) ? chars(page, row, r.value(u"pictureTo"_s).toInt()) : QString())
                         + u'|' + r.value(u"webPictures"_s).toStringList().join(u' ');
            }
        } else if (op == u"Ke") {
            const QString text = edit(n(1));
            result = copyResult(page.copyEditText(n(1), unitsOf(text, n(2)), unitsOf(text, n(3)), n(4) != 0));
        } else if (op == u"e") {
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
        steps.append(dump(page, host, rec, result));
    }
    std::cout << QString(steps.join(G)).toUtf8().toHex().toStdString() << '\n';
}

} // namespace

int main(int argc, char **argv)
{
    QGuiApplication app(argc, argv);
    platform::installQtClipboard();
    std::string line;
    while (std::getline(std::cin, line)) {
        run(fromHex(line).split(R));
        std::cout.flush();
    }
    return 0;
}
