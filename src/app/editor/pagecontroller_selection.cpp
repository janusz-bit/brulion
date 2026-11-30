// PageController: the block selection and the clipboard (docs/UI.md "Selecting and copying") —
// see the "Block selection" part of pagecontroller.h.
#include "pagecontroller.h"

#include "blocklistmodel.h"
#include "blocktext.h"
#include "editorhost.h"

#include "markdown/blockclipboard.h"
#include "markdown/inline.h"
#include "stats/textstats.h"
#include "util/paths.h"
#include "webpicture/webpicture.h"

#include <QClipboard>
#include <QCoreApplication>
#include <QGuiApplication>
#include <QMimeData>
#include <QPointer>
#include <QRegularExpression>
#include <QTimer>

#if QT_CONFIG(thread) && !defined(Q_OS_WASM)
#include <QThreadPool>
#endif

#include <algorithm>
#include <ranges>

using namespace Qt::StringLiterals;

namespace brulion::editor {

using markdown::BlockDocument;
using markdown::EditResult;
using markdown::RowRange;

namespace {

/// The text of the last cut in this app and the block ids it took away: pasting that text is a
/// move, which keeps the ids (on any page — the vault's index still lists them until the cut page
/// is saved and read again). The page they were cut from is asked whether it has them again (the
/// cut undone).
struct LastCut {
    QString text;
    QSet<QString> ids;
    QPointer<PageController> source;
    QString path;
};
LastCut &lastCut()
{
    static LastCut cut;
    return cut;
}

/// The text this app put on the clipboard last: its HTML is never converted back (the text is
/// the Markdown it was made from).
QString &lastCopied()
{
    static QString text;
    return text;
}

/// Pasted text as compared with a cut: LF line breaks, no line breaks at the end.
QString normalizedPaste(const QString &text)
{
    QString t = text;
    t.replace(u"\r\n"_s, u"\n"_s).replace(u'\r', u'\n');
    while (t.endsWith(u'\n'))
        t.chop(1);
    return t;
}

/// Does clipboard text look like Markdown (then its HTML is not converted: the text is what the
/// other app — Obsidian, a code editor, this app — meant)? Also what only this dialect writes and
/// an HTML rendering loses: block ids, `key:: value` properties, task and reminder signifiers,
/// display formulas, footnotes.
bool looksLikeMarkdown(const QString &text)
{
    static const QRegularExpression block(
            u"(^|\\n)[ \\t]*([-*+][ \\t]|\\d{1,9}[.)][ \\t]|#{1,6}[ \\t]|>|```|~~~|\\||[A-Za-z0-9_-]+::)"_s);
    static const QRegularExpression inl(
            u"\\[\\[|\\]\\(|\\*\\*|__|~~|==|\\(\\(|`|\\$\\$|\\[\\^|(^|\\s)\\^[A-Za-z0-9-]+($|\\n)|[📅📆🗓⏳⌛🛫➕✅❌🔁⏰🔺⏫🔼🔽⏬]"_s);
    return block.match(text).hasMatch() || inl.match(text).hasMatch();
}

/// HTML this app put on the clipboard (io::clipboardHtml marks it with io::ClipboardHtmlMarker;
/// the editor does not link the io module): its text is the Markdown it was made from — also
/// after a restart, when lastCopied() no longer knows it.
bool isOwnHtml(const QString &html)
{
    return html.contains(u"<meta name=\"generator\" content=\"Brulion\">"_s);
}

QVariantMap failure(const QString &reason)
{
    return {{u"ok"_s, false}, {u"reason"_s, reason}, {u"count"_s, 0}};
}

QVariantMap statsMap(stats::TextStats s, qsizetype length)
{
    return {{u"words"_s, s.words},
            {u"characters"_s, s.characters},
            {u"charactersNoSpaces"_s, s.charactersNoSpaces},
            {u"readingMinutes"_s, s.readingMinutes},
            {u"length"_s, qlonglong(length)}};
}

/// Text that may carry block ids (`^id`, `id::`): the cheap test before looking for them.
bool mayHaveBlockIds(const QString &text)
{
    return text.contains(u'^') || text.contains(u"::");
}

/// The rows of the page's own properties (the frontmatter at its top): never part of a range,
/// never replaced by a paste.
int pinnedRows(const BlockDocument &doc)
{
    int pinned = 0;
    while (pinned < doc.count() && doc.at(pinned).kind == BlockKind::Frontmatter)
        ++pinned;
    return pinned;
}

/// Append `range` to the ascending `runs`, joined to the last run when it goes on from it.
void addRun(QList<RowRange> &runs, RowRange range)
{
    if (!runs.isEmpty() && runs.constLast().first + runs.constLast().count == range.first)
        runs.last().count += range.count;
    else
        runs.append(range);
}

} // namespace

// --- State ------------------------------------------------------------------------------------------

RowRange PageController::rangeOf(int anchor, int focus) const
{
    if (!validRow(anchor) || !validRow(focus))
        return {};
    const BlockDocument &doc = m_model->document();
    const auto [first, last] = std::minmax(anchor, focus);
    // Subtrees nest: a row inside an earlier row's subtree ends within it.
    int end = first;
    for (int r = first; r <= last; ++r) {
        if (r >= end) {
            const RowRange sub = doc.subtreeRange(r);
            end = std::max(end, sub.first + sub.count);
        }
    }
    return {first, end - first};
}

RowRange PageController::selectionRange() const
{
    if (m_pickedUids.isEmpty())
        return rangeOf(selectionAnchorRow(), selectedRow());
    // Picked blocks: one run only when they leave no gap.
    const QList<int> rows = selectionRowList();
    if (rows.isEmpty() || rows.last() - rows.first() + 1 != rows.size())
        return {};
    return {rows.first(), int(rows.size())};
}

QList<int> PageController::selectionTops() const
{
    const BlockDocument &doc = m_model->document();
    if (m_pickedUids.isEmpty()) {
        const RowRange range = rangeOf(selectionAnchorRow(), selectedRow());
        return range.count > 0 ? doc.rangeTops(range.first, range.last()) : QList<int>();
    }
    QList<int> rows;
    for (const quint64 uid : m_pickedUids) {
        if (const int row = m_model->rowOfUid(uid); row >= 0)
            rows.append(row);
    }
    // (Ascending, and none inside another's subtree — whatever edits did to them meanwhile.)
    return markdown::topRows(doc, rows);
}

QList<int> PageController::selectionRowList() const
{
    QList<int> rows;
    if (m_pickedUids.isEmpty()) {
        const RowRange range = rangeOf(selectionAnchorRow(), selectedRow());
        for (int r = range.first; r < range.first + range.count; ++r)
            rows.append(r);
        return rows;
    }
    const BlockDocument &doc = m_model->document();
    for (const int top : selectionTops()) {
        const RowRange sub = doc.subtreeRange(top);
        for (int r = sub.first; r < sub.first + sub.count; ++r)
            rows.append(r);
    }
    return rows;
}

void PageController::updateSelection()
{
    if (m_selectionHold > 0)
        return; // a selection command runs: its end updates once
    // Picked blocks that are gone (deleted, an undo, an external change) leave the selection; one
    // left is a range of one block, none an empty selection.
    if (!m_pickedUids.isEmpty()) {
        m_pickedUids.removeIf([this](quint64 uid) { return m_model->rowOfUid(uid) < 0; });
        if (m_pickedUids.size() <= 1) {
            m_anchorUid = m_selectedUid = m_pickedUids.value(0, 0);
            m_pickedUids.clear();
        } else if (!m_pickedUids.contains(m_selectedUid)) {
            m_anchorUid = m_selectedUid = m_pickedUids.constLast();
        }
    }
    // An end that is gone (deleted, an undo, an external change) takes the other one's place.
    if (m_selectedUid && m_model->rowOfUid(m_selectedUid) < 0)
        m_selectedUid = 0;
    if (m_anchorUid && m_model->rowOfUid(m_anchorUid) < 0)
        m_anchorUid = 0;
    if (!m_anchorUid)
        m_anchorUid = m_selectedUid;
    if (!m_selectedUid)
        m_selectedUid = m_anchorUid;
    const QList<int> rows = selectionRowList();
    QSet<quint64> uids;
    int count = 0;
    int first = -1;
    int last = -1;
    for (const int r : rows) {
        uids.insert(m_model->uidAt(r));
        if (m_model->isRowVisible(r)) {
            ++count;
            if (first < 0)
                first = r;
            last = r;
        }
    }
    const bool uidsChanged = uids != m_model->selectedUids();
    m_model->setSelectedUids(uids);
    // (Visibility is current only now: a lone selected note-mode frontmatter shows when selected.)
    if (rows.size() == 1 && count == 0 && m_model->isRowVisible(rows.first())) {
        count = 1;
        first = last = rows.first();
    }
    const bool contiguous = rows.isEmpty() || rows.last() - rows.first() + 1 == rows.size();
    const int anchorRow = selectionAnchorRow();
    const int focusRow = selectedRow();
    if (!uidsChanged && count == m_selectionCount && first == m_selectionFirst && last == m_selectionLast
        && anchorRow == m_selectionAnchorRow && focusRow == m_selectionFocusRow && contiguous == m_selectionContiguous)
        return;
    m_selectionCount = count;
    m_selectionFirst = first;
    m_selectionLast = last;
    m_selectionAnchorRow = anchorRow;
    m_selectionFocusRow = focusRow;
    m_selectionContiguous = contiguous;
    Q_EMIT selectedRowChanged();
    Q_EMIT selectionChanged();
}

void PageController::selectRange(int anchor, int focus)
{
    if (anchor != focus && validRow(anchor) && validRow(focus)) {
        // The frontmatter and page properties are never part of a range (they stay at the top).
        const int pinned = pinnedRows(m_model->document());
        anchor = std::max(anchor, pinned);
        focus = std::max(focus, pinned);
    }
    if (!validRow(anchor) || !validRow(focus)) {
        clearSelection();
        return;
    }
    if (m_editingUid)
        stopEditing();
    m_pickedUids.clear(); // a range replaces blocks picked one by one
    m_anchorUid = m_model->uidAt(anchor);
    m_selectedUid = m_model->uidAt(focus);
    updateSelection();
}

QString PageController::toggleSelected(int row)
{
    if (!validRow(row) || m_model->document().at(row).kind == BlockKind::Frontmatter)
        return {};
    const quint64 uid = m_model->uidAt(row);
    // The block being edited joins the selection (as Shift+click starts from it).
    const quint64 edited = m_editingUid;
    if (m_editingUid)
        stopEditing(); // (may close a lone fence: rows are read again below)
    const BlockDocument &doc = m_model->document();
    QList<quint64> picks = m_pickedUids;
    if (picks.isEmpty()) {
        for (const int top : selectionTops()) {
            if (doc.at(top).kind != BlockKind::Frontmatter)
                picks.append(m_model->uidAt(top));
        }
        if (picks.isEmpty() && edited && m_model->rowOfUid(edited) >= 0 && edited != uid)
            picks.append(edited);
    }
    const int at = int(picks.indexOf(uid));
    const int clicked = m_model->rowOfUid(uid);
    QString result;
    if (at >= 0) {
        picks.removeAt(at);
        result = u"removed"_s;
    } else {
        // Inside a picked block's subtree: selected with that block, it cannot leave alone (a
        // child of the block that was being edited: that block is selected).
        for (int p = doc.parent(clicked); p >= 0; p = doc.parent(p)) {
            if (picks.contains(m_model->uidAt(p))) {
                if (!m_selectedUid && picks.size() == 1) {
                    m_anchorUid = m_selectedUid = picks.constFirst();
                    updateSelection();
                }
                return u"inParent"_s;
            }
        }
        // Picked blocks inside its subtree now come with it.
        const RowRange sub = doc.subtreeRange(clicked);
        picks.removeIf([&](quint64 u) {
            const int r = m_model->rowOfUid(u);
            return r > clicked && r < sub.first + sub.count;
        });
        picks.append(uid);
        result = u"added"_s;
    }
    if (picks.size() <= 1) {
        m_pickedUids.clear();
        m_anchorUid = m_selectedUid = picks.value(0, 0);
    } else {
        m_pickedUids = picks;
        m_anchorUid = m_selectedUid = result == u"added" ? uid : picks.constLast();
    }
    updateSelection();
    return result;
}

void PageController::extendSelectionTo(int row)
{
    if (!validRow(row))
        return;
    int anchor = selectionAnchorRow();
    if (anchor < 0)
        anchor = editingRow() >= 0 ? editingRow() : row;
    selectRange(anchor, row);
}

bool PageController::extendSelection(int step)
{
    int anchor = selectionAnchorRow();
    int focus = selectedRow();
    if (focus < 0 || anchor < 0) {
        if (editingRow() < 0)
            return false;
        anchor = focus = editingRow();
    }
    const RowRange current = rangeOf(anchor, focus);
    const auto selectable = [&](int r) { return r >= 0 && m_model->document().at(r).kind != BlockKind::Frontmatter; };
    int target = -1;
    if (step > 0) {
        // Down past what is selected (the selected subtrees, folded children too), or the top end
        // comes down.
        target = m_model->nextVisibleRow(focus >= anchor ? current.last() : focus);
    } else if (focus <= anchor) {
        target = m_model->previousVisibleRow(std::min(focus, current.first));
    } else {
        // The bottom end goes up until the selection changes (a row inside a selected parent's
        // subtree changes nothing); past the anchor it extends above it.
        target = focus;
        do {
            target = m_model->previousVisibleRow(target);
        } while (selectable(target) && rangeOf(anchor, target) == current);
    }
    // Up never onto the page's properties.
    if (target < 0 || (step <= 0 && !selectable(target)))
        return false;
    selectRange(anchor, target);
    return true;
}

void PageController::selectAll()
{
    const BlockDocument &doc = m_model->document();
    int first = zoomBlock();
    if (first < 0) {
        first = m_model->firstVisibleRow();
        while (first >= 0 && doc.at(first).kind == BlockKind::Frontmatter)
            first = m_model->nextVisibleRow(first);
    }
    const int last = m_model->lastVisibleRow();
    if (first < 0 || last < first)
        return;
    selectRange(first, last);
}

void PageController::clearSelection()
{
    if (!m_selectedUid && !m_anchorUid && m_selectionCount == 0)
        return;
    resetSelection();
    updateSelection();
}

QVariantList PageController::selectedRows() const
{
    QVariantList out;
    for (const int r : selectionRowList())
        out.append(r);
    return out;
}

QList<quint64> PageController::selectedTaskUids() const
{
    QList<quint64> out;
    const auto take = [&](int r) {
        const BlockKind kind = m_model->document().at(r).kind;
        if (m_model->isRowVisible(r) && (kind == BlockKind::ListItem || kind == BlockKind::Paragraph))
            out.append(m_model->uidAt(r));
    };
    if (!m_pickedUids.isEmpty()) {
        // The picked blocks themselves, not the children they bring along.
        for (const int top : selectionTops())
            take(top);
        return out;
    }
    const int anchor = selectionAnchorRow();
    const int focus = selectedRow();
    if (anchor < 0 || focus < 0)
        return out;
    // From one end to the other: not the children the last block brings along.
    for (int r = std::min(anchor, focus); r <= std::max(anchor, focus); ++r)
        take(r);
    return out;
}

// --- Copying -----------------------------------------------------------------------------------------

QString PageController::selectionMarkdown() const
{
    const QList<int> tops = selectionTops();
    if (tops.isEmpty())
        return {};
    return markdown::blocksMarkdown(m_model->document(), tops);
}

QVariantMap PageController::pageStats() const
{
    if (!m_loaded)
        return {};
    const QString content = m_sourceMode ? sourceText() : text();
    return statsMap(stats::countMarkdown(content), content.size());
}

void PageController::countPageStats()
{
    const quint64 request = ++m_statsRequest;
    const quint64 load = m_loadGeneration;
    if (!m_loaded) {
        QMetaObject::invokeMethod(
                this,
                [this, request, load] {
                    if (request == m_statsRequest && load == m_loadGeneration)
                        Q_EMIT pageStatsCounted({});
                },
                Qt::QueuedConnection);
        return;
    }
    // The text now (implicitly shared: the worker reads its own copy).
    const QString content = m_sourceMode ? sourceText() : text();
    const QPointer<PageController> self(this);
    auto deliver = [self, request, load](const QVariantMap &stats) {
        if (self && request == self->m_statsRequest && load == self->m_loadGeneration)
            Q_EMIT self->pageStatsCounted(stats);
    };
#if QT_CONFIG(thread) && !defined(Q_OS_WASM)
    QThreadPool::globalInstance()->start([content, deliver = std::move(deliver)] {
        const QVariantMap stats = statsMap(stats::countMarkdown(content), content.size());
        QMetaObject::invokeMethod(
                QCoreApplication::instance(), [deliver, stats] { deliver(stats); }, Qt::QueuedConnection);
    });
#else
    QTimer::singleShot(0, this, [content, deliver = std::move(deliver)] {
        deliver(statsMap(stats::countMarkdown(content), content.size()));
    });
#endif
}

QVariantMap PageController::selectionStats(const QString &editSelection) const
{
    const QString selected = !editSelection.isEmpty() ? editSelection : selectionMarkdown();
    if (selected.isEmpty())
        return {};
    return statsMap(stats::countMarkdown(selected, stats::CountOptions{.page = false}), selected.size());
}

QString PageController::selectionPlainText() const
{
    const QList<int> tops = selectionTops();
    if (tops.isEmpty())
        return {};
    markdown::PlainTextOptions options;
    const QPointer<EditorHost> host = m_host;
    options.blockText = [host](const QString &id) { return host ? host->blockText(id) : QString(); };
    return markdown::blocksPlainText(m_model->document(), tops, options);
}

QVariantMap PageController::writeClipboard(const QString &text, const LazyHtmlMimeData::Render &html)
{
    const qsizetype bytes = text.toUtf8().size();
    if (bytes > ClipboardLimit)
        return failure(u"tooLarge"_s);
    QClipboard *clipboard = qGuiApp ? QGuiApplication::clipboard() : nullptr;
    if (!clipboard)
        return failure(u"noClipboard"_s);
    QMimeData *mime = nullptr; // the clipboard takes it
    if (html && !clipboardReadsAtOnce()) {
        // Linux desktops (X11, Wayland): rendered when an application asks for it (a paste into a mail or office app);
        // their clipboards take megabytes, so the HTML has no limit of its own.
        mime = new LazyHtmlMimeData(text, html);
    } else {
        mime = new QMimeData;
        mime->setText(text);
        // Android, the browser and Windows take every flavour now: the formatted one only while both fit (the
        // Markdown alone is never cut short).
        if (html) {
            const QString rendered = html();
            if (!rendered.isEmpty() && bytes + rendered.toUtf8().size() <= ClipboardLimit)
                mime->setHtml(rendered);
        }
    }
    clipboard->setMimeData(mime);
    // X11 / Wayland: the primary selection too (a middle click pastes it).
    if (clipboard->supportsSelection())
        clipboard->setText(text, QClipboard::Selection);
    // Read back: a platform without a clipboard (or one that refused) must not be told "copied".
    if (clipboard->text() != text)
        return failure(u"noClipboard"_s);
    lastCopied() = text;
    return {{u"ok"_s, true}, {u"reason"_s, QString()}, {u"count"_s, 1}};
}

QVariantMap PageController::copySelection(bool plainText)
{
    const QString text = plainText ? selectionPlainText() : selectionMarkdown();
    if (text.isEmpty())
        return failure(u"empty"_s);
    LazyHtmlMimeData::Render html;
    if (!plainText && m_host) {
        // A snapshot of the Markdown; the host may be gone when another app asks.
        const QPointer<EditorHost> host = m_host;
        html = [host, text, path = m_path] { return host ? host->renderHtml(text, path) : QString(); };
    }
    QVariantMap result = writeClipboard(text, html);
    if (result.value(u"ok"_s).toBool())
        result.insert(u"count"_s, std::max(1, m_selectionCount));
    return result;
}

QVariantMap PageController::cutSelection()
{
    if (refusesEdit())
        return readOnlyResult();
    const int count = m_selectionCount;
    QVariantMap result = copySelection(false);
    if (!result.value(u"ok"_s).toBool())
        return result;
    // A paste of this text is a move: the ids of the cut blocks stay theirs.
    QSet<QString> ids;
    for (const int r : selectionRowList()) {
        if (const QString id = m_model->document().at(r).blockId; !id.isEmpty())
            ids.insert(id);
    }
    recordCut(selectionMarkdown(), ids);
    result.insert(u"row"_s, deleteSelection());
    result.insert(u"count"_s, std::max(1, count));
    return result;
}

QVariantMap PageController::copyEditText(int row, int from, int to, bool cut)
{
    if (!validRow(row))
        return failure(u"empty"_s);
    const QString edit = m_model->editTextAt(row);
    from = snapToCharacter(edit, std::clamp(from, 0, int(edit.size())));
    to = snapToCharacter(edit, std::clamp(to, 0, int(edit.size())));
    if (to < from)
        std::swap(from, to);
    if (from == to)
        return failure(u"empty"_s);
    const QString text = edit.mid(from, to - from);
    const QVariantMap result = writeClipboard(text, {});
    if (cut && result.value(u"ok"_s).toBool()) {
        // The block's id cut with its text (`… ^abc`) is moved, not copied, by its next paste.
        QSet<QString> ids;
        const QString own = m_model->document().at(row).blockId;
        if (!own.isEmpty() && text.contains(own) && markdown::blockIdsOf(text).contains(own))
            ids.insert(own);
        recordCut(text, ids);
    }
    return result;
}

// --- Editing the selection ---------------------------------------------------------------------------

int PageController::deleteSelection()
{
    if (refusesEdit())
        return -1;
    const QList<int> tops = selectionTops();
    if (tops.isEmpty())
        return -1;
    const int zoom = zoomBlock();
    const bool removesZoom = zoom >= 0 && selectionRowList().contains(zoom);
    const int prev = m_model->previousVisibleRow(tops.first());
    // The runs of selected rows, removed the last one first (the rows before it keep their places).
    QList<RowRange> runs;
    for (const int top : tops)
        addRun(runs, m_model->document().subtreeRange(top));
    beginCommand();
    ++m_selectionHold; // from the deleted blocks to the one before them, nothing empty between
    EditResult r;
    bool changed = false;
    for (const RowRange &run : std::views::reverse(std::as_const(runs))) {
        r = applyOp([&](BlockDocument &d) { return d.removeRange(run.first, run.last()); });
        changed = changed || r.changed();
    }
    int focusRow = -1;
    if (changed) {
        focusRow = prev >= 0 ? prev : (r.focus >= 0 && validRow(r.focus) ? r.focus : -1);
        if (focusRow >= 0 && !m_model->isRowVisible(focusRow))
            focusRow = m_model->firstVisibleRow();
        if (focusRow >= 0 && m_model->document().at(focusRow).kind == BlockKind::Frontmatter)
            focusRow = -1; // not the page's properties: nothing selected then
    }
    // The block before the range is selected (the undo step brings the deleted ones back selected).
    m_pickedUids.clear();
    m_anchorUid = m_selectedUid = focusRow >= 0 ? m_model->uidAt(focusRow) : 0;
    --m_selectionHold;
    updateSelection();
    endCommand(currentFocus());
    if (removesZoom)
        zoomTo(-1);
    return selectedRow();
}

bool PageController::canIndentSelection() const
{
    const QList<int> tops = selectionTops();
    const BlockDocument &doc = m_model->document();
    const int zoom = zoomBlock();
    return !tops.isEmpty() && std::ranges::none_of(tops, [&](int t) {
        return t == zoom || (documentMode() && doc.at(t).kind != BlockKind::ListItem);
    });
}

bool PageController::indentSelection()
{
    if (refusesEdit())
        return false;
    const RowRange range = selectionRange();
    if (range.count <= 0 || !canIndentSelection())
        return false;
    const BlockDocument &doc = m_model->document();
    const QList<int> tops = doc.rangeTops(range.first, range.last());
    QList<quint64> topUids;
    for (const int t : tops)
        topUids.append(m_model->uidAt(t));
    beginCommand();
    const EditResult r = applyOp([&](BlockDocument &d) { return d.indentRange(range.first, range.last()); });
    // The new parents must show their new children.
    bool unfolded = false;
    for (const quint64 uid : std::as_const(topUids)) {
        const int parent = m_model->document().parent(m_model->rowOfUid(uid));
        if (r.changed() && parent >= 0 && m_model->isCollapsed(parent)) {
            m_model->setCollapsed(parent, false);
            unfolded = true;
        }
    }
    if (unfolded) {
        updateSelection();
        Q_EMIT foldStateChanged();
    }
    endCommand(currentFocus());
    return r.changed();
}

bool PageController::outdentSelection()
{
    if (refusesEdit())
        return false;
    const RowRange range = selectionRange();
    if (range.count <= 0)
        return false;
    const BlockDocument &doc = m_model->document();
    const int zoom = zoomBlock();
    // Out of the zoomed subtree, or the zoomed block itself: not here.
    if (std::ranges::any_of(doc.rangeTops(range.first, range.last()),
                            [&](int t) { return t == zoom || (zoom >= 0 && doc.parent(t) == zoom); }))
        return false;
    beginCommand();
    const EditResult r = applyOp([&](BlockDocument &d) { return d.outdentRange(range.first, range.last()); });
    endCommand(currentFocus());
    return r.changed();
}

bool PageController::moveSelectionUp()
{
    if (refusesEdit())
        return false;
    const RowRange range = selectionRange();
    const int zoom = zoomBlock();
    if (range.count <= 0 || (zoom >= range.first && zoom <= range.last()))
        return false;
    beginCommand();
    const EditResult r = applyOp([&](BlockDocument &d) { return d.moveRangeUp(range.first, range.last()); });
    endCommand(currentFocus());
    return r.changed();
}

bool PageController::moveSelectionDown()
{
    if (refusesEdit())
        return false;
    const RowRange range = selectionRange();
    const int zoom = zoomBlock();
    if (range.count <= 0 || (zoom >= range.first && zoom <= range.last()))
        return false;
    beginCommand();
    const EditResult r = applyOp([&](BlockDocument &d) { return d.moveRangeDown(range.first, range.last()); });
    endCommand(currentFocus());
    return r.changed();
}

bool PageController::placeInZoom(BlockPlace place) const
{
    const int zoom = zoomBlock();
    if (zoom < 0)
        return true;
    const BlockDocument &doc = m_model->document();
    return place.gap > zoom && place.gap <= doc.subtreeRange(zoom).last() + 1 && place.depth > doc.at(zoom).depth;
}

std::optional<QList<MoveStep>> PageController::selectionMovePlan(BlockPlace place) const
{
    // (No selection: planBlockMove() has no blocks. The zoomed block in it: every place inside the
    // zoom is inside the blocks moved, which planBlockMove() refuses.)
    const RowRange range = selectionRange();
    if (m_readOnly || !m_selectionContiguous || !placeInZoom(place))
        return std::nullopt;
    return planBlockMove(m_model->document(), range.first, range.last(), place);
}

bool PageController::canMoveSelectionTo(BlockPlace place) const
{
    return selectionMovePlan(place).has_value();
}

bool PageController::moveSelectionTo(BlockPlace place)
{
    if (refusesEdit())
        return false;
    const std::optional<QList<MoveStep>> steps = selectionMovePlan(place);
    if (!steps)
        return false;
    const RowRange range = selectionRange();
    const QList<int> tops = m_model->document().rangeTops(range.first, range.last());
    const quint64 first = m_model->uidAt(tops.first());
    const quint64 last = m_model->uidAt(tops.last());
    beginCommand();
    for (const MoveStep step : *steps)
        applyOp([&](BlockDocument &d) { return applyMoveStep(d, first, last, step); });
    // Their new parent shows them.
    const int parent = m_model->document().parent(m_model->rowOfUid(first));
    if (parent >= 0 && m_model->isCollapsed(parent)) {
        m_model->setCollapsed(parent, false);
        updateSelection();
        Q_EMIT foldStateChanged();
    }
    endCommand(currentFocus());
    return true;
}

bool PageController::canInsertBlocksAt(BlockPlace place) const
{
    return !m_readOnly && placeInZoom(place) && placeTarget(m_model->document(), place).has_value();
}

std::optional<BlockDocument> PageController::movedBlocks(const QString &markdown, int depth)
{
    // A move: the blocks' ids go with them (only one this page has already is left out).
    const QStringList ids = markdown::blockIdsOf(markdown);
    BlockDocument blocks(withoutTakenIds(markdown, QSet<QString>(ids.cbegin(), ids.cend())).trimmed());
    // (A paragraph, a heading, a table… only at the top level.)
    const bool nested = depth > 0;
    if (nested && std::ranges::any_of(std::views::iota(0, blocks.count()),
                                      [&](int k) { return blocks.at(k).kind != BlockKind::ListItem; }))
        return std::nullopt;
    return blocks;
}

int PageController::insertMovedBlock(int after, const BlockDocument &blocks, int k, int depth)
{
    // BlockDocument::insertAfter: deeper than `after` makes it its first child, else it follows the
    // subtree of `after`'s ancestor at that depth; a block that is no list item written as it is.
    // (One that is no list item comes only at the top level: `depth` and its own are 0.)
    const markdown::BlockEntry &e = blocks.at(k);
    const bool listItem = e.kind == BlockKind::ListItem;
    const QString body = listItem ? e.body : blocks.blockSource(k);
    return applyOp([&](BlockDocument &d) { return d.insertAfter(after, body, depth + e.depth, listItem); }).focus;
}

markdown::RowRange PageController::insertBlocksAt(BlockPlace place, const QString &markdown)
{
    if (refusesEdit() || !canInsertBlocksAt(place))
        return {};
    const std::optional<BlockDocument> blocks = movedBlocks(markdown, place.depth);
    if (!blocks)
        return {};
    // Each block after the one before it — the first one after the row before the place.
    int last = place.gap - 1;
    int first = -1;
    beginCommand();
    for (int k = 0; k < blocks->count(); ++k) {
        const int row = insertMovedBlock(last, *blocks, k, place.depth);
        last = row >= 0 ? row : last;
        first = first < 0 ? row : first;
    }
    const RowRange rows = first >= 0 ? RowRange{first, last - first + 1} : RowRange{};
    // (Redone, they are selected.)
    Focus focus;
    focus.selectionAnchor = first;
    focus.selectionFocus = first;
    endCommand(focus);
    return rows;
}

void PageController::setSelectionTaskStatus(const QString &status)
{
    if (refusesEdit())
        return;
    const QList<quint64> uids = selectedTaskUids();
    if (uids.isEmpty())
        return;
    beginCommand();
    for (const quint64 uid : uids) {
        const int row = m_model->rowOfUid(uid);
        if (row < 0)
            continue;
        const std::optional<TaskStatus> now = m_model->shapeAt(row).task;
        // Only what changes (a recurring task completed again would get another occurrence).
        if ((status.isEmpty() && !now) || (now && taskStatusFromName(status) == now))
            continue;
        applyTaskStatus(row, status);
    }
    endCommand(currentFocus());
}

void PageController::cycleSelectionTasks()
{
    if (refusesEdit())
        return;
    const QList<quint64> uids = selectedTaskUids();
    if (uids.isEmpty())
        return;
    const std::optional<TaskStatus> first = m_model->shapeAt(m_model->rowOfUid(uids.first())).task;
    QString next;
    if (!first)
        next = u"todo"_s;
    else if (*first == TaskStatus::Todo)
        next = u"doing"_s;
    else if (*first == TaskStatus::Doing)
        next = u"done"_s;
    setSelectionTaskStatus(next);
}

// --- Pasting -----------------------------------------------------------------------------------------

bool PageController::isOwnCopy(const QString &text) const
{
    return !lastCopied().isEmpty() && normalizedPaste(text) == normalizedPaste(lastCopied());
}

void PageController::recordCut(const QString &text, const QSet<QString> &ids)
{
    lastCut() = {normalizedPaste(text), ids, this, m_path};
}

bool PageController::hasBlockId(const QString &id) const
{
    const BlockDocument &doc = m_model->document();
    return std::ranges::any_of(std::views::iota(0, doc.count()), [&](int i) { return doc.at(i).blockId == id; });
}

QSet<QString> PageController::cutIdsFor(const QString &text) const
{
    const LastCut &cut = lastCut();
    if (cut.text.isEmpty() || cut.ids.isEmpty() || normalizedPaste(text) != cut.text)
        return {};
    // The cut page has them again (the cut was undone): a paste is a copy. Asked while it shows
    // that page, else its saved file (it was saved when it closed), read and parsed once.
    QSet<QString> freed = cut.ids;
    if (const PageController *source = cut.source.data(); source && source->m_path == cut.path) {
        freed.removeIf([source](const QString &id) { return source->hasBlockId(id); });
    } else if (m_host && !cut.path.isEmpty()) {
        bool ok = false;
        const QString saved = m_host->read(cut.path, &ok);
        const QStringList savedIds = ok ? markdown::blockIdsOf(saved) : QStringList();
        for (const QString &id : savedIds)
            freed.remove(id);
    }
    return freed;
}

QString PageController::withoutTakenIds(const QString &text, const QSet<QString> &freed, bool indexed)
{
    if (!mayHaveBlockIds(text) || markdown::blockIdsOf(text).isEmpty())
        return text;
    QSet<QString> here;
    const BlockDocument &doc = m_model->document();
    for (int i = 0; i < doc.count(); ++i) {
        if (!doc.at(i).blockId.isEmpty())
            here.insert(doc.at(i).blockId);
    }
    const QPointer<EditorHost> host = m_host;
    if (host && !indexed)
        host->finishIndexing(); // every id of the vault known
    const QString out = markdown::withoutBlockIds(text, [&](const QString &id) {
        if (here.contains(id))
            return true;
        if (freed.contains(id))
            return false;
        return host && host->blockIdTaken(id);
    });
    // A move happens once: a second paste of the cut text is a copy.
    if (!freed.isEmpty() && normalizedPaste(text) == lastCut().text)
        lastCut() = {};
    return out;
}

QVariantMap PageController::replaceSelection(const QString &pasted)
{
    if (refusesEdit())
        return readOnlyResult();
    const auto result = [](int row, int count) { return QVariantMap{{u"row"_s, row}, {u"count"_s, count}}; };
    const QList<int> selected = selectionRowList();
    QString text = normalizedPaste(pasted);
    if (selected.isEmpty() || text.trimmed().isEmpty())
        return result(-1, 0);
    const int zoom = zoomBlock();
    if (zoom >= 0 && selected.contains(zoom))
        return result(-1, 0); // the zoomed block stays (paste into it instead)
    // A pasted note's YAML frontmatter cannot go into the middle of a page (Logseq page
    // properties can: a block of `key:: value` lines, as pasteText() inserts them). Nothing else:
    // nothing changes.
    const auto yaml = [](const markdown::BlockEntry &e) {
        return e.kind == BlockKind::Frontmatter && e.body.startsWith(u"---"_s);
    };
    if (const BlockDocument probe(text);
        std::ranges::all_of(std::views::iota(0, probe.count()), [&](int k) { return yaml(probe.at(k)); }))
        return result(-1, 0);
    const BlockDocument &doc = m_model->document();
    // The page's own properties are never replaced: selected, the paste goes in below them.
    const int pinned = pinnedRows(doc);
    // The runs of replaced rows (a selection with gaps has several: the paste goes where the first
    // one was).
    QList<RowRange> runs;
    for (const int r : selected) {
        if (r >= pinned)
            addRun(runs, {r, 1});
    }
    const bool removes = !runs.isEmpty();
    const int first = removes ? runs.first().first : std::max(selected.first(), pinned);
    // The replaced blocks' ids may go on in the pasted text (pasting a block over itself).
    QSet<QString> freed = cutIdsFor(text);
    for (const RowRange &run : std::as_const(runs)) {
        for (int r = run.first; r <= run.last(); ++r) {
            if (!doc.at(r).blockId.isEmpty())
                freed.insert(doc.at(r).blockId);
        }
    }
    const bool hasNext = first < doc.count();
    const int baseDepth = removes ? doc.at(first).depth : 0;
    const bool intoList = hasNext && doc.at(first).kind == BlockKind::ListItem;
    const int prev = first - 1;
    // Every id of the vault known before the command (completing the index signals).
    if (m_host && mayHaveBlockIds(text))
        m_host->finishIndexing();
    beginCommand();
    ++m_selectionHold; // from the replaced blocks to the pasted ones, nothing empty between
    for (const RowRange &run : std::views::reverse(std::as_const(runs)))
        applyOp([&](BlockDocument &d) { return d.removeRange(run.first, run.last()); });
    text = withoutTakenIds(text, freed, true);
    const BlockDocument pasteDoc(text);
    int after = prev;
    quint64 firstUid = 0;
    quint64 lastUid = 0;
    const int firstDepth = pasteDoc.isEmpty() ? 0 : pasteDoc.at(0).depth;
    for (int k = 0; k < pasteDoc.count(); ++k) {
        const markdown::BlockEntry &e = pasteDoc.at(k);
        if (yaml(e))
            continue;
        const int depth = baseDepth + std::max(0, e.depth - firstDepth);
        QString body = e.body;
        if (const QString closing = missingClosingFence(body); !closing.isEmpty())
            body += u'\n' + closing;
        const EditResult r = applyOp([&](BlockDocument &d) {
            return d.insertAfter(after, body, depth, intoList || e.kind == BlockKind::ListItem);
        });
        if (r.focus >= 0) {
            after = r.focus;
            lastUid = m_model->uidAt(after);
            if (!firstUid)
                firstUid = lastUid;
        }
    }
    m_pickedUids.clear();
    m_anchorUid = firstUid;
    m_selectedUid = lastUid;
    --m_selectionHold;
    updateSelection();
    endCommand(currentFocus());
    return result(selectedRow(), m_selectionCount);
}

QString PageController::clipboardText() const
{
    QClipboard *clipboard = qGuiApp ? QGuiApplication::clipboard() : nullptr;
    const QMimeData *mime = clipboard ? clipboard->mimeData() : nullptr;
    if (!mime)
        return {};
    const QString text = mime->hasText() ? mime->text() : QString();
    // HTML from another app (a browser, an office suite) whose text is not Markdown: its structure
    // (lists, headings, links, emphasis) as Markdown. Not this app's own copy: its text is the
    // Markdown (the last one compared as pasted: line breaks may have changed on the way). The
    // HTML is read once: on X11 every read is a transfer from the application that owns it.
    if (mime->hasHtml() && m_host && !isOwnCopy(text) && !looksLikeMarkdown(text)) {
        if (const QString html = mime->html(); !isOwnHtml(html)) {
            const QString converted = m_host->htmlToMarkdown(html);
            if (!converted.trimmed().isEmpty())
                return converted;
        }
    }
    return text;
}

bool PageController::isPictureAddress(const QString &text)
{
    if (text.isEmpty() || std::ranges::any_of(text, [](QChar c) { return c.isSpace(); }))
        return false;
    const QUrl url = webpicture::webUrl(text);
    return url.isValid() && paths::isPicturePath(url.path());
}

void PageController::notePastedPictures(QVariantMap &out, const QStringList &before, const QString &pasted) const
{
    if (isOwnCopy(pasted))
        return; // moved or copied in this app: nothing new to offer
    // (Only what the paste wrote: the page's pictures may change for other reasons meanwhile.)
    const QStringList added = pastedWebPictures(pasted, before, webPictureUrls());
    if (!added.isEmpty())
        out.insert(u"webPictures"_s, added);
}

QVariantMap PageController::pasteClipboard(int row, int from, int to)
{
    if (refusesEdit())
        return readOnlyResult();
    const QString text = clipboardText();
    if (text.isEmpty() || !validRow(row))
        return {{u"row"_s, -1}, {u"cursor"_s, -1}};
    const QStringList before = webPictureUrls();
    const bool showsPictures = showsEmbeds(m_model->shapeAt(row).view);
    QVariantMap out = pasteText(row, from, to, text);
    const int pastedRow = out.value(u"row"_s).toInt();
    if (pastedRow < 0)
        return out;
    // A browser's "Copy image address": the address alone, as a bare URL in the text. The editor
    // offers it as a picture (urlToPicture()); the address stays what was pasted until then.
    const QString address = text.trimmed();
    QString markdown = text;
    while (markdown.endsWith(u'\n') || markdown.endsWith(u'\r'))
        markdown.chop(1);
    if (showsPictures && pastedRow == row && !markdown.contains(u'\n') && isPictureAddress(address)) {
        const int tail = int(markdown.size() - (markdown.lastIndexOf(address) + address.size()));
        const int urlTo = out.value(u"cursor"_s).toInt() - tail;
        const int urlFrom = urlTo - int(address.size());
        const QString edit = m_model->editTextAt(row);
        // Only where the text reads it as a bare address of its own: not in a link (`![](…)`,
        // `[x](…)`: it is one already), an autolink `<…>`, inline code, a comment or a formula.
        bool bare = false;
        if (urlFrom >= 0 && edit.mid(urlFrom, address.size()) == address) {
            for (const Link &link : markdown::extractInline(edit).links) {
                if (link.kind == LinkKind::Url && link.from == urlFrom && link.to == urlTo)
                    bare = true;
                else if (link.from < urlTo && link.to > urlFrom) {
                    bare = false;
                    break;
                }
            }
        }
        if (bare) {
            out.insert(u"pictureUrl"_s, address);
            out.insert(u"pictureFrom"_s, urlFrom);
            out.insert(u"pictureTo"_s, urlTo);
            return out;
        }
    }
    notePastedPictures(out, before, text);
    return out;
}

QVariantMap PageController::pasteOverSelection()
{
    if (refusesEdit())
        return readOnlyResult();
    const QString text = clipboardText();
    const QStringList before = webPictureUrls();
    QVariantMap out = replaceSelection(text);
    if (out.value(u"row"_s).toInt() >= 0)
        notePastedPictures(out, before, text);
    return out;
}

} // namespace brulion::editor
