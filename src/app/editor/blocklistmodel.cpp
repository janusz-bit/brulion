#include "blocklistmodel.h"
#include "blockmargin.h"
#include "taskhelpers.h"
#include "util/colors.h"

#include "markdown/logbook.h"
#include "markdown/taskdeps.h"

#include "blockrender_p.h"
#include "editorhost.h"
#include "queryhost.h"
#include "renderedtextref.h"
#include "spellcheck.h"
#include "spellmarks.h"

#include "calc/calc.h"
#include "chart/chart.h"
#include "dataview/dataview.h"
#include "index/vaultindex.h"
#include "markdown/inline.h"
#include "markdown/linkformat.h"
#include "markdown/math.h"
#include "media/media.h"
#include "util/paths.h"

#include "picturesize.h"
#include "webpicture/webpicture.h"

#include <QFileInfo>
#include <QRegularExpression>
#include <QScopedValueRollback>
#include <QSet>
#include <QUrl>

#include <algorithm>
#include <cmath>
#include <limits>
#include <memory>

using namespace Qt::StringLiterals;

namespace brulion::editor {

namespace {

const QList<int> StructuralRoles{BlockListModel::DepthRole,         BlockListModel::HasChildrenRole,
                                 BlockListModel::CollapsedRole,     BlockListModel::VisibleRole,
                                 BlockListModel::IsEditingRole,     BlockListModel::IsSelectedRole,
                                 BlockListModel::IsZoomRootRole,    BlockListModel::PrevKindRole,
                                 BlockListModel::SelectionEdgeRole, BlockListModel::ShownRole,
                                 BlockListModel::HiddenCountRole};

/// The roles an edit of a block's text in place (BlockChange::Changed) can change: all but the
/// structural ones, the line, the uid and the results (refresh() tells those when they differ).
const QList<int> TextRoles{Qt::DisplayRole,
                           BlockListModel::RawRole,
                           BlockListModel::BodyRole,
                           BlockListModel::EditTextRole,
                           BlockListModel::EditOffsetRole,
                           BlockListModel::HtmlRole,
                           BlockListModel::RenderedTextRole,
                           BlockListModel::DocDepthRole,
                           BlockListModel::KindRole,
                           BlockListModel::ViewRole,
                           BlockListModel::HeadingLevelRole,
                           BlockListModel::LangRole,
                           BlockListModel::TaskStatusRole,
                           BlockListModel::TaskDatedRole,
                           BlockListModel::BlockIdRole,
                           BlockListModel::EmbedsRole,
                           BlockListModel::OnlyEmbedsRole,
                           BlockListModel::PropertiesRole,
                           BlockListModel::PropertiesInfoRole,
                           BlockListModel::QueryRole,
                           BlockListModel::CalloutTypeRole,
                           BlockListModel::CalloutFoldedRole,
                           BlockListModel::PlainTextRole,
                           BlockListModel::TransclusionsRole,
                           BlockListModel::ListMarkerRole,
                           BlockListModel::NoteModeOnlyRole,
                           BlockListModel::TagTintRole,
                           BlockListModel::TagTintModeRole,
                           BlockListModel::MarginTicksRole};

/// Where a selected row sits in the band of selected visible rows (selectionEdge role).
enum SelectionEdge : quint8 { NoEdge, SingleEdge, FirstEdge, MiddleEdge, LastEdge };

QString selectionEdgeName(quint8 edge)
{
    switch (edge) {
    case SingleEdge: return u"single"_s;
    case FirstEdge: return u"first"_s;
    case MiddleEdge: return u"middle"_s;
    case LastEdge: return u"last"_s;
    default: return {};
    }
}

QString alignName(calc::TableAlign a)
{
    switch (a) {
    case calc::TableAlign::Left: return u"left"_s;
    case calc::TableAlign::Center: return u"center"_s;
    case calc::TableAlign::Right: return u"right"_s;
    case calc::TableAlign::None: break;
    }
    return {};
}

/// The text may hold an inline calculation (`` `= expr` ``): its rendering depends on the calc
/// variables above the block. Like InlineRenderer, which trims the code span's content (line
/// breaks read as spaces), any whitespace may stand between the backtick and the `=`: a code
/// span whose text starts on the next line of the block (`` `⏎= cena`` ``) is one too. In a
/// quote or callout that next line starts with its `>` prefix, which the renderer strips, so
/// after a line break `>` is skipped as well.
bool hasInlineCalc(const QString &text)
{
    for (qsizetype i = text.indexOf(u'`'); i >= 0; i = text.indexOf(u'`', i + 1)) {
        qsizetype j = i + 1;
        bool lineBreak = false;
        while (j < text.size() && (text[j].isSpace() || (lineBreak && text[j] == u'>'))) {
            lineBreak = lineBreak || text[j] == u'\n';
            ++j;
        }
        if (j < text.size() && text[j] == u'=')
            return true;
    }
    return false;
}

/// The text may hold a block reference (`((id))`, `[[…#^id]]`): its rendering shows the
/// referenced block's text, which may be on this page and change with any edit of it.
bool hasBlockRef(const QString &text)
{
    return text.contains(u"((") || text.contains(u"#^");
}

/// RenderRead values, comparable: a page icon, a block's text, a task dependency.
QString iconValue(const markdown::PageIcon &icon)
{
    return QString::number(int(icon.kind)) + u':' + icon.name;
}

QString textValue(const std::optional<QString> &text)
{
    return text ? u'1' + *text : u"0"_s;
}

/// A macro's view as a comparable value: its state, then each piece's kind, tone, weight and text.
QString macroValue(const markdown::MacroView &view)
{
    QString out = QString::number(int(view.state)) + u'\x1f' + view.message;
    for (const markdown::MacroPiece &p : view.pieces)
        out += u'\x1e' + QString::number(int(p.kind)) + p.tone + (p.bold ? u'b' : u'-') + p.text + u'\x1f' + p.page;
    return out;
}

/// An inline query's view as a comparable value.
QString inlineQueryValue(const std::optional<markdown::InlineQueryView> &view)
{
    return view ? u'1' + view->markdown + u'\x1f' + view->text + u'\x1f' + view->error : u"0"_s;
}

/// The inline Dataview query `expr` of the note `path` through the host's QueryHost (docs/SYNTAX.md
/// §10 "Inline queries"): its value, or its message; nullopt for no Dataview expression or no value.
std::optional<markdown::InlineQueryView> inlineQueryOf(brulion::EditorHost *host, const QString &path,
                                                       const QString &expr)
{
    auto *queries = qobject_cast<brulion::QueryHost *>(host);
    if (!queries)
        return std::nullopt;
    const QVariantMap value = queries->evaluateDataview(expr, path);
    const QString kind = value.value(u"kind"_s).toString();
    if (kind == u"error")
        return markdown::InlineQueryView{QString(), QString(), value.value(u"text"_s).toString()};
    if (kind != u"value")
        return std::nullopt;
    return markdown::InlineQueryView{value.value(u"markdown"_s).toString(), value.value(u"text"_s).toString(), QString()};
}

QString dependencyValue(const std::optional<markdown::TaskDependencyView> &dep)
{
    return dep ? (dep->open ? u"o"_s : u"c"_s) + dep->text : u"0"_s;
}

/// The uids of the document's blocks, in order.
QList<quint64> uidsOf(const markdown::BlockDocument &doc)
{
    QList<quint64> uids;
    uids.reserve(doc.count());
    for (int i = 0; i < doc.count(); ++i)
        uids.append(doc.at(i).uid);
    return uids;
}

/// What replaceContent() matches blocks by: kind, text and depth (a block whose kind changed
/// with the same text — `key:: value` lines moved to the top become page properties — is
/// another one).
QStringList blockSources(const markdown::BlockDocument &doc)
{
    QStringList sources;
    sources.reserve(doc.count());
    for (int i = 0; i < doc.count(); ++i) {
        const markdown::BlockEntry &e = doc.at(i);
        sources.append(QString::number(int(e.kind)) + u'|' + e.prefix + e.body + u'|' + QString::number(e.depth));
    }
    return sources;
}

/// Longest common subsequence of two lists of strings as matched index pairs, with common
/// prefix/suffix trimmed first; a middle part too large for the quadratic table is treated as
/// completely replaced.
QList<std::pair<int, int>> matchBlocks(const QStringList &a, const QStringList &b)
{
    QList<std::pair<int, int>> pairs;
    int start = 0;
    while (start < a.size() && start < b.size() && a[start] == b[start]) {
        pairs.append({start, start});
        ++start;
    }
    int endA = int(a.size());
    int endB = int(b.size());
    QList<std::pair<int, int>> suffix;
    while (endA > start && endB > start && a[endA - 1] == b[endB - 1]) {
        --endA;
        --endB;
        suffix.prepend({endA, endB});
    }
    const int n = endA - start;
    const int m = endB - start;
    if (n > 0 && m > 0 && qint64(n) * m <= 4'000'000) {
        // dp[i][j] = LCS of a[start+i..endA) and b[start+j..endB).
        std::vector<int> dp(size_t(n + 1) * size_t(m + 1), 0);
        const auto at = [&](int i, int j) -> int & { return dp[size_t(i) * size_t(m + 1) + size_t(j)]; };
        for (int i = n - 1; i >= 0; --i) {
            for (int j = m - 1; j >= 0; --j)
                at(i, j) = a[start + i] == b[start + j] ? at(i + 1, j + 1) + 1 : std::max(at(i + 1, j), at(i, j + 1));
        }
        int i = 0;
        int j = 0;
        while (i < n && j < m) {
            if (a[start + i] == b[start + j]) {
                pairs.append({start + i, start + j});
                ++i;
                ++j;
            } else if (at(i + 1, j) >= at(i, j + 1)) {
                ++i;
            } else {
                ++j;
            }
        }
    }
    pairs.append(suffix);
    return pairs;
}

/// The end of the line of `s` that starts at `from`: lines as text::splitLines() and the
/// BlockDocument count them ("\n", "\r\n", a lone "\r").
qsizetype lineEnd(QStringView s, qsizetype from)
{
    while (from < s.size() && s[from] != u'\n' && s[from] != u'\r')
        ++from;
    return from;
}

/// The start of the line after the one of `s` that ends at `end` (lineEnd()).
qsizetype nextLine(QStringView s, qsizetype end)
{
    return end + (end + 1 < s.size() && s[end] == u'\r' && s[end + 1] == u'\n' ? 2 : 1);
}

/// The text has fence characters (``` / ~~~).
bool hasFence(QStringView s)
{
    return s.contains(u"```") || s.contains(u"~~~");
}

/// Whether text of a block can never change what calculations see, wherever the block sits
/// outside calc fences and the frontmatter: no fence characters (``` / ~~~), no `key:: value`
/// property and no line that could open or close frontmatter (--- / ... after whitespace). A
/// superset of the lines calc::PageCalc reacts to there (fences, property lines, delimiters).
bool calcInert(QStringView s)
{
    if (hasFence(s) || s.contains(u"::"))
        return false;
    for (qsizetype start = 0; start <= s.size();) {
        const qsizetype end = lineEnd(s, start);
        const QStringView line = s.sliced(start, end - start).trimmed();
        if (line.startsWith(u"---") || line.startsWith(u"..."))
            return false;
        start = nextLine(s, end);
    }
    return true;
}

/// `html` (rendered from text that starts `by` code units into the text the ranges name) with the
/// ranges of its token and day links (`date:`, `reminder:`, `recur:`, `prio:`, `day:`) moved by
/// `by`. The renderer escapes the note's text, so every `href="` in it is one of its own links.
QString shiftRangeLinks(const QString &html, qsizetype by)
{
    static const QRegularExpression link(u"href=\"(date|reminder|recur|prio|day|macro):(\\d+)-(\\d+)\""_s);
    QString out;
    qsizetype last = 0;
    for (auto it = link.globalMatch(html); it.hasNext();) {
        const QRegularExpressionMatch m = it.next();
        out += QStringView(html).sliced(last, m.capturedStart() - last);
        out += u"href=\""_s + m.captured(1) + u':' + QString::number(m.captured(2).toLongLong() + by) + u'-'
               + QString::number(m.captured(3).toLongLong() + by) + u'"';
        last = m.capturedEnd();
    }
    out += QStringView(html).sliced(last);
    return out;
}

/// shiftRangeLinks() of traced HTML: the anchors follow the longer or shorter numbers.
void shiftRangeLinks(markdown::TracedHtml &traced, qsizetype by)
{
    static const QRegularExpression link(u"href=\"(date|reminder|recur|prio|day|macro):(\\d+)-(\\d+)\""_s);
    QString out;
    qsizetype last = 0;
    QList<std::pair<qsizetype, qsizetype>> changes; // {end in the old HTML, growth}
    for (auto it = link.globalMatch(traced.html); it.hasNext();) {
        const QRegularExpressionMatch m = it.next();
        out += QStringView(traced.html).sliced(last, m.capturedStart() - last);
        const QString written = u"href=\""_s + m.captured(1) + u':' + QString::number(m.captured(2).toLongLong() + by)
                                + u'-' + QString::number(m.captured(3).toLongLong() + by) + u'"';
        out += written;
        changes.append({m.capturedEnd(), written.size() - m.capturedLength()});
        last = m.capturedEnd();
    }
    out += QStringView(traced.html).sliced(last);
    traced.html = std::move(out);
    const auto moved = [&](qsizetype at) {
        qsizetype shift = 0;
        for (const auto &[end, grown] : std::as_const(changes)) {
            if (end <= at)
                shift += grown;
        }
        return at + shift;
    };
    for (markdown::HtmlSourceAnchor &a : traced.anchors) {
        a.htmlFrom = moved(a.htmlFrom);
        a.htmlTo = moved(a.htmlTo);
    }
}

} // namespace

namespace detail {

markdown::TracedHtml renderBodyTraced(const markdown::BlockEntry &e, const BlockShape &s,
                                      const markdown::InlineRenderer &renderer, int *renderOffset)
{
    markdown::TracedHtml traced;
    int offset = 0;
    switch (s.view) {
    case BlockView::Text:
        if (!onlyEmbeds(e.body, true))
            traced = e.kind == BlockKind::Paragraph ? renderer.renderBlockTraced(e.body, BlockKind::Paragraph)
                                                    : renderer.renderTraced(e.body);
        break;
    case BlockView::Heading:
        if (e.kind == BlockKind::Heading) {
            traced = renderer.renderBlockTraced(e.body, BlockKind::Heading);
        } else {
            const QString rest = e.body.mid(s.editOffset);
            const qsizetype nl = rest.indexOf(u'\n');
            offset = s.editOffset;
            traced.append(renderer.renderBlockTraced(nl < 0 ? rest : rest.left(nl), BlockKind::Heading), offset);
            if (nl >= 0) {
                markdown::TracedHtml more =
                        renderer.renderBlockTraced(QStringView(rest).sliced(nl + 1), BlockKind::Paragraph);
                shiftRangeLinks(more, nl + 1);
                traced.append(u"<br/>");
                traced.append(more, offset + nl + 1);
            }
        }
        break;
    case BlockView::Quote: traced = renderer.renderBlockTraced(e.body, BlockKind::Quote); break;
    case BlockView::Callout: traced = renderer.renderBlockTraced(e.body, BlockKind::Callout); break;
    case BlockView::Html: traced = renderer.renderBlockTraced(e.body, BlockKind::Html); break;
    case BlockView::Math: traced.html = markdown::renderMath(s.editText, true); break;
    default: break;
    }
    if (renderOffset)
        *renderOffset = offset;
    return traced;
}

QString renderBodyHtml(const markdown::BlockEntry &e, const BlockShape &s, const markdown::InlineRenderer &renderer,
                       int *renderOffset)
{
    QString html;
    int offset = 0;
    switch (s.view) {
    case BlockView::Text:
        // renderBlock(): only a list item's leading "[ ]" / "TODO" is a task marker (SYNTAX §5); a
        // paragraph starting with one shows it as text.
        html = onlyEmbeds(e.body, true)         ? QString()
               : e.kind == BlockKind::Paragraph ? renderer.renderBlock(e.body, BlockKind::Paragraph)
                                                : renderer.render(e.body);
        break;
    case BlockView::Heading:
        if (e.kind == BlockKind::Heading) {
            html = renderer.renderBlock(e.body, BlockKind::Heading);
        } else {
            // "# Title" inside a list item: the heading line, then any further lines.
            const QString rest = e.body.mid(s.editOffset);
            const qsizetype nl = rest.indexOf(u'\n');
            offset = s.editOffset;
            html = renderer.renderBlock(nl < 0 ? rest : rest.left(nl), BlockKind::Heading);
            // The lines after the heading are text (a "TODO" there is no task marker); their chips
            // name ranges of `rest`, as the heading line's do.
            if (nl >= 0)
                html += u"<br/>"_s
                        + shiftRangeLinks(renderer.renderBlock(QStringView(rest).sliced(nl + 1), BlockKind::Paragraph),
                                          nl + 1);
        }
        break;
    case BlockView::Quote: html = renderer.renderBlock(e.body, BlockKind::Quote); break;
    case BlockView::Callout: html = renderer.renderBlock(e.body, BlockKind::Callout); break;
    case BlockView::Html: html = markdown::InlineRenderer::escape(e.body); break;
    case BlockView::Math:
        // ```math / ```latex / ```tex: the LaTeX source stays in the file, the delegate shows
        // the formula (docs/SYNTAX.md §11, markdown/math.h).
        html = markdown::renderMath(s.editText, true);
        break;
    default: break;
    }
    if (renderOffset)
        *renderOffset = offset;
    return html;
}

// (The renderer's colours from QML's map: blockrender_p.h.)
namespace {

// A colour of the map as the renderer writes it ("#rrggbb", "#aarrggbb"); `fallback` when none.
QString colorString(const QVariant &v, const QString &fallback)
{
    // (An invalid variant reads as "": no colour either. A QColor from QML gives its text through
    // Qt's own conversion; read without QColor: util/colors.h.)
    const std::optional<util::Rgba> c = util::parseColor(v.toString());
    return c ? util::colorHex(*c) : fallback;
}

} // namespace

markdown::Palette rendererPalette(const QVariantMap &map)
{
    markdown::Palette p;
    const auto set = [&map](QString &colour, const QString &key) { colour = colorString(map.value(key), colour); };
    set(p.link, u"link"_s);
    set(p.unresolved, u"unresolved"_s);
    set(p.muted, u"muted"_s);
    set(p.codeBackground, u"codeBackground"_s);
    set(p.highlightBackground, u"highlightBackground"_s);
    const auto chip = [&set](markdown::ChipColors &c, const QString &name) {
        set(c.foreground, name + u"Fg"_s);
        set(c.background, name + u"Bg"_s);
    };
    chip(p.tag, u"tag"_s);
    chip(p.due, u"due"_s);
    chip(p.overdue, u"overdue"_s);
    chip(p.scheduled, u"scheduled"_s);
    chip(p.reminder, u"reminder"_s);
    chip(p.alarm, u"alarm"_s);
    chip(p.recurrence, u"recurrence"_s);
    chip(p.done, u"done"_s);
    chip(p.neutral, u"neutral"_s);
    return p;
}

QString richTextToPlain(const QString &html)
{
    // The entities the renderer writes.
    struct Entity {
        QStringView name;
        char16_t decoded;
    };
    static constexpr Entity Entities[] = {{u"nbsp", u'\u00a0'}, {u"amp", u'&'},  {u"lt", u'<'},
                                          {u"gt", u'>'},        {u"quot", u'"'}, {u"#39", u'\''}};
    QString out;
    out.reserve(html.size());
    bool inTag = false;
    for (qsizetype i = 0; i < html.size(); ++i) {
        const QChar c = html[i];
        if (inTag) {
            inTag = c != u'>';
            continue;
        }
        if (c == u'<') {
            inTag = true;
            if (QStringView(html).sliced(i).startsWith(u"<br"))
                out += u' ';
            continue;
        }
        if (c == u'&') {
            const qsizetype semi = html.indexOf(u';', i);
            if (semi > i && semi - i <= 6) {
                const QStringView entity = QStringView(html).sliced(i + 1, semi - i - 1);
                const auto known = std::ranges::find(Entities, entity, &Entity::name);
                if (known != std::ranges::end(Entities)) {
                    out += QChar(known->decoded);
                    i = semi;
                    continue;
                }
            }
        }
        out += c;
    }
    return out;
}

} // namespace detail

BlockListModel::BlockListModel(QObject *parent) : QAbstractListModel(parent), m_today(QDate::currentDate()) { }

BlockListModel::~BlockListModel() = default;

int BlockListModel::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_rows.size());
}

QHash<int, QByteArray> BlockListModel::roleNames() const
{
    // Built once: the views ask on every model reset, OutlineModel on every rebuild.
    static const QHash<int, QByteArray> names{
            {RawRole, "raw"},
            {BodyRole, "body"},
            {EditTextRole, "editText"},
            {EditOffsetRole, "editOffset"},
            {HtmlRole, "html"},
            {RenderedTextRole, "renderedText"},
            {DepthRole, "depth"},
            {DocDepthRole, "docDepth"},
            {KindRole, "kind"},
            {ViewRole, "view"},
            {HeadingLevelRole, "headingLevel"},
            {LangRole, "lang"},
            {HasChildrenRole, "hasChildren"},
            {CollapsedRole, "collapsed"},
            {HiddenCountRole, "hiddenCount"},
            {VisibleRole, "visible"},
            {TaskStatusRole, "taskStatus"},
            {BlockIdRole, "blockId"},
            {IsEditingRole, "isEditing"},
            {IsSelectedRole, "isSelected"},
            {IsZoomRootRole, "isZoomRoot"},
            {CalcResultsRole, "calcResults"},
            {TableDataRole, "tableData"},
            {ChartDataRole, "chartData"},
            {EmbedsRole, "embeds"},
            {OnlyEmbedsRole, "onlyEmbeds"},
            {PropertiesRole, "properties"},
            {QueryRole, "query"},
            {CalloutTypeRole, "calloutType"},
            {CalloutFoldedRole, "calloutFolded"},
            {LineRole, "line"},
            {UidRole, "uid"},
            {PlainTextRole, "plainText"},
            {TransclusionsRole, "transclusions"},
            {ListMarkerRole, "listMarker"},
            {PrevKindRole, "prevKind"},
            {SelectionEdgeRole, "selectionEdge"},
            {NoteModeOnlyRole, "noteModeOnly"},
            {PropertiesInfoRole, "propertiesInfo"},
            {TaskDatedRole, "taskDated"},
            {ShownRole, "shown"},
            {TagTintRole, "tagTint"},
            {TagTintModeRole, "tagTintMode"},
            {MarginTicksRole, "marginTicks"},
    };
    return names;
}

QString BlockListModel::text() const
{
    if (!m_textValid) {
        m_text = m_doc.toString();
        m_textValid = true;
    }
    return m_text;
}

int BlockListModel::docIndexOfRow(int row) const
{
    if (row < 0 || row >= m_rows.size())
        return -1;
    return m_docIndex.value(m_rows[row], -1);
}

BlockListModel::RowState &BlockListModel::stateFor(quint64 uid) const
{
    return m_state[uid];
}

const BlockListModel::RowState *BlockListModel::stateOf(int row) const
{
    if (row < 0 || row >= m_rows.size())
        return nullptr;
    return &stateFor(m_rows[row]);
}

int BlockListModel::rowOfUid(quint64 uid) const
{
    // Outside replays rows and document indices coincide.
    return m_docIndex.value(uid, -1);
}

quint64 BlockListModel::uidAt(int row) const
{
    return row >= 0 && row < m_rows.size() ? m_rows[row] : 0;
}

const BlockShape &BlockListModel::cachedShape(int row) const
{
    static const BlockShape empty;
    const int i = docIndexOfRow(row);
    if (i < 0)
        return empty;
    RowState &st = stateFor(m_rows[row]);
    if (!st.shapeValid) {
        const markdown::BlockEntry &e = m_doc.at(i);
        st.shape = shapeOf(e);
        st.noteModeOnly = st.shape.view == BlockView::Frontmatter && onlyNoteModeKey(e.body);
        st.shapeValid = true;
    }
    return st.shape;
}

BlockShape BlockListModel::shapeAt(int row) const
{
    return cachedShape(row);
}

QString BlockListModel::editTextAt(int row) const
{
    return cachedShape(row).editText;
}

namespace {

/// The views whose prose spell checking covers (InlineEditor.spellChecked: not code, calculations,
/// queries, formulas, tables or the html view).
bool spellChecked(BlockView view)
{
    return view == BlockView::Text || view == BlockView::Heading || view == BlockView::Quote
           || view == BlockView::Callout;
}

} // namespace

QString BlockListModel::spellMarkedHtml(int row, SpellCheck *spell, const QString &color) const
{
    const int i = docIndexOfRow(row);
    if (i < 0)
        return {};
    const QString html = renderHtml(i);
    if (!spell || !spellChecked(cachedShape(row).view))
        return html;
    const markdown::BlockEntry &e = m_doc.at(i);
    const QList<spell::WordSpan> wrong = spell->wrongWords(e.body);
    if (wrong.isEmpty())
        return html;
    RowState &st = stateFor(e.uid);
    if (st.spellHtmlOf.isSharedWith(html) && st.spellWrong == wrong && st.spellColor == color)
        return st.spellHtml;
    const QList<markdown::HtmlSourceAnchor> &anchors = anchorsAt(i); // (st.html: the same text again)
    st.spellHtml = markMisspelledHtml(st.html, anchors, e.body, wrong, color);
    st.spellHtmlOf = st.html;
    st.spellWrong = wrong;
    st.spellColor = color;
    return st.spellHtml;
}

QVariantMap BlockListModel::misspelledInRendered(int row, int position, SpellCheck *spell) const
{
    const int i = docIndexOfRow(row);
    if (i < 0 || !spell || position < 0 || !spellChecked(cachedShape(row).view))
        return {};
    const markdown::BlockEntry &e = m_doc.at(i);
    const QList<spell::WordSpan> wrong = spell->wrongWords(e.body);
    if (wrong.isEmpty())
        return {};
    const std::shared_ptr<const markdown::RenderedText> shown = renderedTextAt(i);
    for (const spell::WordSpan &w : wrong) {
        // Only a word shown as it is written (what spellMarkedHtml() underlines).
        const auto [from, to] = shown->displayRange(w.from, w.to);
        if (from < 0 || to - from != w.length() || position < from || position > to)
            continue;
        return {{u"from"_s, int(w.from)},
                {u"to"_s, int(w.to)},
                {u"word"_s, spell::checkedText(e.body, w)},
                {u"text"_s, e.body.mid(w.from, w.length())}};
    }
    return {};
}

int BlockListModel::renderOffsetAt(int row) const
{
    const int i = docIndexOfRow(row);
    if (i < 0)
        return 0;
    (void)renderHtml(i); // renders when needed
    return stateFor(m_rows[row]).renderOffset;
}

void BlockListModel::rebuildIndex()
{
    m_docIndex.clear();
    m_docIndex.reserve(m_doc.count());
    for (int i = 0; i < m_doc.count(); ++i)
        m_docIndex.insert(m_doc.at(i).uid, i);
}

void BlockListModel::resetContent(const QString &content)
{
    beginResetModel();
    m_doc.setContent(content);
    m_text = content;
    m_textValid = true;
    m_state.clear();
    m_rows = uidsOf(m_doc);
    rebuildIndex();
    m_zoomUid = 0;
    m_collapsed.clear();
    m_editingUid = 0;
    m_selectedUids.clear();
    calcContentChanged();
    {
        // The views read every row anew after the reset: no dataChanged inside it.
        const QScopedValueRollback resetting(m_resetting, true);
        refresh(true);
    }
    endResetModel();
    Q_EMIT countChanged();
}

QHash<quint64, quint64> BlockListModel::replaceContent(const QString &content)
{
    markdown::BlockDocument fresh(content, &m_doc); // unchanged blocks keep their parse
    QList<std::pair<int, int>> pairs = matchBlocks(blockSources(m_doc), blockSources(fresh));
    // A leading frontmatter block whose text changed keeps its row (see the file comment): the
    // old and the new block at the same index (0 or 1: YAML, then `key::` lines) are both left
    // unmatched, are both frontmatter of the same form, and pairing them keeps the order.
    QSet<int> changedInPlace; // indices in the new document
    for (int k = 0; k < 2 && k < m_doc.count() && k < fresh.count(); ++k) {
        const markdown::BlockEntry &o = m_doc.at(k);
        const markdown::BlockEntry &n = fresh.at(k);
        if (o.kind != BlockKind::Frontmatter || n.kind != BlockKind::Frontmatter)
            break;
        const auto yaml = [](const QString &body) { return body.trimmed().startsWith(u"---"); };
        if (yaml(o.body) != yaml(n.body))
            continue;
        const bool matched =
                std::any_of(pairs.cbegin(), pairs.cend(), [k](const auto &p) { return p.first == k || p.second == k; });
        if (matched)
            continue;
        QList<std::pair<int, int>> paired = pairs;
        paired.append({k, k});
        std::ranges::sort(paired);
        bool ordered = true;
        for (qsizetype q = 1; q < paired.size() && ordered; ++q)
            ordered = paired[q].second > paired[q - 1].second;
        if (!ordered)
            continue;
        pairs = paired;
        changedInPlace.insert(k);
    }

    // The kept blocks are the same blocks: they keep their uids (rows, cached state, folds, zoom,
    // editing and selection stay with them).
    const int oldCount = int(m_rows.size());
    const int newCount = fresh.count();
    QList<std::pair<int, quint64>> adopted;
    adopted.reserve(pairs.size());
    QList<bool> keptOld(oldCount);
    QList<bool> keptNew(newCount);
    QHash<quint64, quint64> mapping;
    for (const auto &[o, n] : std::as_const(pairs)) {
        const quint64 uid = m_rows.at(o);
        keptOld[o] = true;
        keptNew[n] = true;
        adopted.append({n, uid});
        mapping.insert(uid, uid);
    }
    fresh.adoptUids(adopted);

    // Remove rows of old blocks that are gone (from the end, so indices stay valid).
    for (int r = oldCount - 1; r >= 0;) {
        if (keptOld.at(r)) {
            --r;
            continue;
        }
        int first = r;
        while (first > 0 && !keptOld.at(first - 1))
            --first;
        beginRemoveRows({}, first, r);
        for (int k = first; k <= r; ++k)
            m_state.remove(m_rows.at(k));
        m_rows.remove(first, r - first + 1);
        endRemoveRows();
        r = first - 1;
    }

    for (RowState &st : m_state)
        st.calcTextValid = false; // the kept blocks' own text may differ in indentation
    for (const int k : std::as_const(changedInPlace))
        invalidateContent(fresh.at(k).uid); // another text (refresh() compares the structural state)
    m_doc = std::move(fresh);
    m_text = content;
    m_textValid = true;
    calcContentChanged();
    rebuildIndex();

    // View state of blocks that are gone.
    if (m_zoomUid && !m_docIndex.contains(m_zoomUid))
        m_zoomUid = 0;
    m_collapsed.removeIf([this](quint64 uid) { return !m_docIndex.contains(uid); });
    if (m_editingUid && !m_docIndex.contains(m_editingUid))
        m_editingUid = 0;
    m_selectedUids.removeIf([this](quint64 uid) { return !m_docIndex.contains(uid); });

    // Insert rows for new blocks.
    for (int r = 0; r < newCount;) {
        if (keptNew.at(r)) {
            ++r;
            continue;
        }
        int last = r;
        while (last + 1 < newCount && !keptNew.at(last + 1))
            ++last;
        beginInsertRows({}, r, last);
        for (int k = r; k <= last; ++k)
            m_rows.insert(k, m_doc.at(k).uid);
        endInsertRows();
        r = last + 1;
    }
    Q_ASSERT(m_rows.size() == m_doc.count());
    if (oldCount != m_rows.size())
        Q_EMIT countChanged();
    refresh(true);
    for (const int k : std::as_const(changedInPlace)) {
        Q_EMIT dataChanged(index(k), index(k));
        // For the caller the block is another one (its text changed): editing it, a selection
        // or a tracked handle on it end as before — an inline editor would hold the old text.
        mapping.remove(m_rows.at(k));
    }
    return mapping;
}

markdown::EditResult BlockListModel::apply(const std::function<markdown::EditResult(markdown::BlockDocument &)> &op)
{
    const int oldCount = int(m_rows.size());
    // A page with calculations: classify its blocks before the edit (once — calc-neutral edits
    // keep the flags current), so that replay() can tell whether this edit is calc-neutral.
    if (m_hasCalcConsumers && !m_calcFlagsValid)
        analyseCalc();
    markdown::EditResult r = op(m_doc);
    if (!r.changed()) {
        // No row changed, yet a page without blocks may have another text: undo / redo of a step
        // that changed only its edges (a BOM, blank lines) — there is no row to report it. Its
        // text costs nothing to make again.
        if (m_doc.isEmpty())
            m_textValid = false;
        return r;
    }
    m_textValid = false;
    m_pageCalc.reset();
    if (m_typingFastPath && isTypingEdit(r)) {
        // Typing: the rows, their uids and document indices stay; refresh what the edit reaches.
        if (!replay(r.changes, m_rows))
            calcContentChanged();
        if (!refreshTyping(r.changes))
            refresh(true);
        return r;
    }
    rebuildIndex();
    const QList<quint64> finalUids = uidsOf(m_doc);
    bool calcNeutral = replay(r.changes, finalUids);
    if (m_rows != finalUids) {
        // Should never happen (the changes describe the edit exactly); stay consistent anyway.
        qWarning("BlockListModel: row changes did not replay, resetting");
        beginResetModel();
        m_rows = finalUids;
        endResetModel();
        calcNeutral = false;
    }
    if (!calcNeutral)
        calcContentChanged();
    if (oldCount != m_rows.size())
        Q_EMIT countChanged();
    refresh(true);
    return r;
}

bool BlockListModel::replay(const QList<markdown::BlockChange> &changes, const QList<quint64> &finalUids)
{
    using Type = markdown::BlockChange::Type;
    // Calc-neutral: every block removed, inserted or changed defines nothing and lies outside
    // calc fences and the frontmatter, before and after the edit (by the flags of the text
    // before it, kept current here); the first row and moves are never neutral (they can change
    // what the first line is or the order of definitions and calculations). Line numbers may
    // shift: every calculation keeps the definitions above it.
    bool neutral = m_calcFlagsValid;
    const auto insensitive = [this](quint64 uid) {
        const auto f = m_calcFlags.constFind(uid);
        return f != m_calcFlags.constEnd() && !f->sensitive;
    };
    const auto inertNow = [this](quint64 uid) {
        const int i = m_docIndex.value(uid, -1);
        return i >= 0 && calcInert(m_doc.blockSource(i)) && calcInert(m_doc.at(i).trailing);
    };
    for (const markdown::BlockChange &c : changes) {
        if (c.count <= 0)
            continue;
        switch (c.type) {
        case Type::Removed: {
            if (c.first < 0 || c.first + c.count > m_rows.size())
                return false;
            neutral = neutral && c.first > 0;
            beginRemoveRows({}, c.first, c.first + c.count - 1);
            for (int k = 0; k < c.count; ++k) {
                const quint64 uid = m_rows.at(c.first + k);
                neutral = neutral && insensitive(uid);
                m_calcFlags.remove(uid);
                m_state.remove(uid);
            }
            m_rows.remove(c.first, c.count);
            endRemoveRows();
            break;
        }
        case Type::Inserted: {
            if (c.first < 0 || c.first > m_rows.size() || c.first + c.count > finalUids.size())
                return false;
            if (neutral) {
                // Not inside a calc fence or the frontmatter: none continues after the block before.
                const auto before =
                        c.first > 0 ? m_calcFlags.constFind(m_rows.at(c.first - 1)) : m_calcFlags.constEnd();
                neutral = before != m_calcFlags.constEnd() && !before->openAfter;
            }
            beginInsertRows({}, c.first, c.first + c.count - 1);
            for (int k = 0; k < c.count; ++k) {
                const quint64 uid = finalUids[c.first + k];
                m_rows.insert(c.first + k, uid);
                m_state.remove(uid);
                neutral = neutral && inertNow(uid);
                if (neutral)
                    m_calcFlags.insert(uid, CalcFlags{false, false});
            }
            endInsertRows();
            break;
        }
        case Type::Moved: {
            neutral = false;
            if (c.first < 0 || c.first + c.count > m_rows.size() || c.destination < 0 || c.destination > m_rows.size()
                || (c.destination >= c.first && c.destination <= c.first + c.count))
                return false;
            if (!beginMoveRows({}, c.first, c.first + c.count - 1, {}, c.destination))
                return false;
            const QList<quint64> part = m_rows.mid(c.first, c.count);
            m_rows.remove(c.first, c.count);
            const int dest = c.destination > c.first ? c.destination - c.count : c.destination;
            for (int k = 0; k < part.size(); ++k)
                m_rows.insert(dest + k, part[k]);
            endMoveRows();
            break;
        }
        case Type::Changed: {
            if (c.first < 0 || c.first + c.count > m_rows.size())
                return false;
            neutral = neutral && c.first > 0;
            for (int k = 0; k < c.count; ++k) {
                const quint64 uid = m_rows.at(c.first + k);
                neutral = neutral && insensitive(uid) && inertNow(uid);
                invalidateContent(uid);
            }
            // The roles of the block's text; refresh() tells the structural ones, the lines and
            // the results that changed.
            Q_EMIT dataChanged(index(c.first), index(c.first + c.count - 1), TextRoles);
            break;
        }
        }
    }
    return neutral;
}

void BlockListModel::invalidateContent(quint64 uid)
{
    auto it = m_state.find(uid);
    if (it == m_state.end())
        return;
    it->shapeValid = false;
    it->htmlValid = false;
    it->embedsValid = false;
    it->transclusionsValid = false;
    it->propertiesValid = false;
    it->resultsValid = false;
    it->calcTextValid = false;
}

void BlockListModel::emitRowsChanged(const QList<int> &rows, const QList<int> &roles)
{
    if (rows.isEmpty() || m_resetting)
        return;
    int start = rows.first();
    int prev = start;
    for (qsizetype k = 1; k <= rows.size(); ++k) {
        if (k < rows.size() && rows[k] == prev + 1) {
            prev = rows[k];
            continue;
        }
        Q_EMIT dataChanged(index(start), index(prev), roles);
        if (k < rows.size()) {
            start = rows[k];
            prev = start;
        }
    }
}

void BlockListModel::refresh(bool contentChanged)
{
    const int n = int(m_rows.size());
    const int zoomRow = m_zoomUid ? rowOfUid(m_zoomUid) : -1;
    if (m_zoomUid && zoomRow < 0)
        m_zoomUid = 0;
    markdown::RowRange zoomRange{0, n};
    int zoomDepth = 0;
    if (zoomRow >= 0) {
        zoomRange = m_doc.subtreeRange(zoomRow);
        zoomDepth = m_doc.at(zoomRow).depth;
    }
    // Forget folds of blocks that no longer exist.
    m_collapsed.removeIf([this](quint64 uid) { return !m_docIndex.contains(uid); });

    QList<char> dirty(n, 0); // structural state changed
    QList<int> visibleRows;  // in order (selection edges)
    QList<int> lineRows;     // blocks moved to other lines of the file by changes above them
    ContentChanges content;
    if (contentChanged)
        m_dependents.clear(); // made again below
    QString prevKind;         // of the last visible row
    int visibleCount = 0;
    for (int row = 0; row < n; ++row) {
        const int i = docIndexOfRow(row);
        if (i < 0)
            continue;
        const markdown::BlockEntry &e = m_doc.at(i);
        // The shape first: it may create the row's state (a reference taken before would dangle).
        bool noteModeOnly = false;
        if (e.kind == BlockKind::Frontmatter) {
            (void)cachedShape(row);
            noteModeOnly = stateFor(e.uid).noteModeOnly;
        }
        RowState &st = stateFor(e.uid);
        const bool hasChildren = m_doc.hasChildren(i);
        const bool collapsed = m_foldingEnabled && hasChildren && m_collapsed.contains(e.uid);
        const int hiddenCount = collapsed ? m_doc.subtreeRange(i).count - 1 : 0;
        const bool editing = m_editingUid && e.uid == m_editingUid;
        const bool selected = !m_selectedUids.isEmpty() && m_selectedUids.contains(e.uid);
        bool visible = zoomRow < 0 || (i >= zoomRange.first && i <= zoomRange.last());
        if (visible && m_foldingEnabled && !m_collapsed.isEmpty()) {
            for (int p = e.parent; p >= 0; p = m_doc.at(p).parent) {
                if (p == zoomRow)
                    break;
                if (m_collapsed.contains(m_doc.at(p).uid)) {
                    visible = false;
                    break;
                }
            }
        }
        // Frontmatter with nothing but the note mode: shown only while it is edited or selected.
        if (noteModeOnly && !editing && !selected)
            visible = false;
        const int displayDepth = std::max(0, e.depth - zoomDepth);
        const bool zoomRoot = row == zoomRow;
        if (hasChildren != st.hasChildren || collapsed != st.collapsed || hiddenCount != st.hiddenCount
            || visible != st.visible || displayDepth != st.displayDepth || editing != st.editing
            || selected != st.selected || zoomRoot != st.zoomRoot || prevKind != st.prevKind) {
            st.hasChildren = hasChildren;
            st.collapsed = collapsed;
            st.hiddenCount = hiddenCount;
            st.visible = visible;
            st.displayDepth = displayDepth;
            st.editing = editing;
            st.selected = selected;
            st.zoomRoot = zoomRoot;
            st.prevKind = prevKind;
            dirty[row] = 1;
        }
        st.structKnown = true;
        st.kind = e.kind;
        st.docDepth = e.depth;
        st.task = e.taskStatus;
        // A fresh state belongs to a row a view fetched in full (inserted, reset): nothing to tell.
        if (e.line != st.line) {
            if (st.line >= 0)
                lineRows.append(row);
            st.line = e.line;
        }
        if (visible) {
            prevKind = kindName(e.kind);
            ++visibleCount;
            visibleRows.append(row);
        } else if (st.selectionEdge != NoEdge) {
            st.selectionEdge = NoEdge;
            dirty[row] = 1;
        }
        if (contentChanged && refreshContent(row, i, content))
            m_dependents.insert(e.uid);
    }
    if (contentChanged)
        m_hasCalcConsumers = content.calcConsumers;
    // The selection band's ends over the visible rows (every row has its state by now: the
    // pointers stay valid, nothing is inserted into m_state below).
    QList<RowState *> shown;
    shown.reserve(visibleRows.size());
    for (const int row : std::as_const(visibleRows))
        shown.append(&stateFor(m_rows[row]));
    for (qsizetype k = 0; k < shown.size(); ++k) {
        RowState &st = *shown[k];
        quint8 edge = NoEdge;
        if (st.selected) {
            const bool before = k > 0 && shown[k - 1]->selected;
            const bool after = k + 1 < shown.size() && shown[k + 1]->selected;
            edge = before && after ? MiddleEdge : before ? LastEdge : after ? FirstEdge : SingleEdge;
        }
        if (edge != st.selectionEdge) {
            st.selectionEdge = edge;
            dirty[visibleRows[k]] = 1;
        }
    }
    QList<int> structural;
    for (int row = 0; row < n; ++row) {
        if (dirty[row])
            structural.append(row);
    }
    emitRowsChanged(structural, StructuralRoles);
    m_visibleRows = std::move(visibleRows);
    if (visibleCount != m_visibleCount) {
        m_visibleCount = visibleCount;
        Q_EMIT visibleCountChanged();
    }
    content.emitTo(*this);
    emitRowsChanged(lineRows, {LineRole});
}

void BlockListModel::ContentChanges::emitTo(BlockListModel &model) const
{
    model.emitRowsChanged(calcRows, {CalcResultsRole});
    model.emitRowsChanged(tableRows, {TableDataRole});
    model.emitRowsChanged(chartRows, {ChartDataRole});
    model.emitRowsChanged(htmlRows, {HtmlRole, RenderedTextRole});
    model.emitRowsChanged(transclusionRows, {TransclusionsRole});
}

bool BlockListModel::refreshContent(int row, int i, ContentChanges &out)
{
    // Results stay while the block and, when they read calc variables, everything its
    // calculations see are unchanged.
    const BlockShape &shape = cachedShape(row);
    const markdown::BlockEntry &e = m_doc.at(i);
    RowState &st = stateFor(e.uid);
    // A block that is no calc block, table or chart any more (its text changed in place: an
    // edit, undo) has no results.
    if (shape.view != BlockView::Calc && !st.calcResults.isEmpty()) {
        st.calcResults.clear();
        out.calcRows.append(row);
    }
    if (shape.view != BlockView::Table && !st.tableData.isEmpty()) {
        st.tableData.clear();
        out.tableRows.append(row);
    }
    if (shape.view != BlockView::Chart && (st.chartValid || !st.chartData.isEmpty())) {
        st.chartData.clear();
        st.chartSource.clear();
        st.chartValid = false;
        out.chartRows.append(row);
    }
    // A chart of a table or a calc block follows every change of the page; one of a query
    // its own text (and the index: invalidateRendering()).
    const bool chartStale =
            shape.view == BlockView::Chart
            && (!st.chartValid || st.chartSource != shape.editText || !st.chartData.value(u"query"_s).toBool());
    if (chartStale && updateChart(st, i, shape.editText))
        out.chartRows.append(row);
    if (shape.view == BlockView::Calc || shape.view == BlockView::Table) {
        if (!st.resultsValid || (st.resultsUseScope && st.resultsEpoch != m_calcEpoch)
            || (shape.view == BlockView::Table && st.resultsUseRefs)) {
            if (shape.view == BlockView::Table) {
                if (updateTable(st, i))
                    out.tableRows.append(row);
            } else {
                QVariantList results = computeCalcResults(i);
                st.resultsValid = true;
                st.resultsEpoch = m_calcEpoch;
                st.resultsUseScope = true;
                if (results != st.calcResults) {
                    st.calcResults = std::move(results);
                    out.calcRows.append(row);
                }
            }
        }
        out.calcConsumers = out.calcConsumers || st.resultsUseScope;
    }
    if (st.htmlValid && st.dependsOnCalc)
        out.calcConsumers = true;
    // A parent task's "3/5" follows its subtasks (their rows changed, not its own).
    const bool progressChanged = st.htmlValid && e.taskStatus && (st.hasChildren || st.htmlProgress.total > 0)
                                 && subtaskProgressAt(i) != st.htmlProgress;
    if (st.htmlValid
        && (progressChanged || st.dependsOnRefs || (st.dependsOnCalc && st.htmlCalcEpoch != m_calcEpoch))) {
        const QString before = st.html;
        st.htmlValid = false;
        if (renderHtml(i) != before)
            out.htmlRows.append(row);
    }
    // Embeds of this page show its current text.
    if (st.transclusionsValid && st.transclusionsLocal) {
        const QVariantList before = st.transclusions;
        st.transclusionsValid = false;
        ensureTransclusions(row);
        if (st.transclusions != before)
            out.transclusionRows.append(row);
    }
    return shape.view == BlockView::Calc || shape.view == BlockView::Table || shape.view == BlockView::Chart
           || (st.htmlValid && (st.dependsOnRefs || st.dependsOnCalc))
           || (st.transclusionsValid && st.transclusionsLocal);
}

bool BlockListModel::isTypingEdit(const markdown::EditResult &r) const
{
    if (m_doc.count() != m_rows.size() || m_resetting)
        return false;
    for (const markdown::BlockChange &c : r.changes) {
        if (c.type != markdown::BlockChange::Type::Changed || c.count <= 0 || c.first < 0
            || c.first + c.count > m_rows.size())
            return false;
        for (int k = c.first; k < c.first + c.count; ++k) {
            const quint64 uid = m_rows.at(k);
            const auto st = m_state.constFind(uid);
            if (m_doc.at(k).uid != uid || st == m_state.constEnd() || !st->structKnown)
                return false;
        }
    }
    return true;
}

bool BlockListModel::refreshTyping(const QList<markdown::BlockChange> &changes)
{
    const int n = int(m_rows.size());
    // What the other rows read of the edited blocks is as it was: their kind (the next row's
    // prevKind, the frontmatter), depth and children (the outline, folds, zoom), the lines of
    // the rows after them. Then no row's structural state changed.
    QList<int> rows;
    for (const markdown::BlockChange &c : changes) {
        for (int k = c.first; k < c.first + c.count; ++k)
            rows.append(k);
    }
    QList<int> ancestorsOf; // rows whose task status changed: their ancestors' progress
    for (const int row : std::as_const(rows)) {
        const markdown::BlockEntry &e = m_doc.at(row);
        const auto st = m_state.constFind(e.uid);
        if (st == m_state.cend() || e.kind != st->kind || e.kind == BlockKind::Frontmatter || e.depth != st->docDepth
            || m_doc.hasChildren(row) != st->hasChildren)
            return false;
        const bool taskChanged = e.taskStatus != st->task;
        // (A row without a state yet: the long way. Nothing here adds states.)
        if (row + 1 < n) {
            const auto next = m_state.constFind(m_rows.at(row + 1));
            if (next == m_state.cend() || m_doc.at(row + 1).line != next->line)
                return false;
        }
        if (taskChanged)
            ancestorsOf.append(row);
    }
    // The rows to look at: the edited ones, the dependents, the ancestors of changed tasks.
    QList<int> visit = rows;
    for (auto it = m_dependents.begin(); it != m_dependents.end();) {
        const int row = rowOfUid(*it);
        if (row < 0) {
            it = m_dependents.erase(it);
            continue;
        }
        visit.append(row);
        ++it;
    }
    for (const int row : std::as_const(ancestorsOf)) {
        for (int p = m_doc.at(row).parent; p >= 0; p = m_doc.at(p).parent)
            visit.append(p);
    }
    std::ranges::sort(visit);
    visit.erase(std::unique(visit.begin(), visit.end()), visit.end());
    // Calc consumers: every row that can be one is a dependent or edited (refreshContent()).
    ContentChanges content;
    for (const int row : std::as_const(visit)) {
        const quint64 uid = m_rows.at(row);
        RowState &st = stateFor(uid);
        st.task = m_doc.at(row).taskStatus;
        if (refreshContent(row, row, content))
            m_dependents.insert(uid);
        else
            m_dependents.remove(uid);
    }
    m_hasCalcConsumers = content.calcConsumers;
    content.emitTo(*this);
    return true;
}

QVariantList BlockListModel::computeCalcResults(int i) const
{
    const markdown::BlockEntry &e = m_doc.at(i);
    const BlockShape s = shapeOf(e);
    const calc::CalcLocale locale = calcLocale();
    calc::Scope scope = *scopeFor(i);
    const QList<calc::CalcLineResult> results = calc::evaluateCalc(s.editText, scope, locale);
    QVariantList out;
    out.reserve(results.size());
    for (const calc::CalcLineResult &r : results) {
        out.append(QVariantMap{{u"line"_s, r.line},
                               {u"value"_s, r.value},
                               {u"error"_s, r.error},
                               {u"assigned"_s, r.assigned},
                               {u"label"_s, r.label}});
    }
    return out;
}

QVariantMap BlockListModel::computeTableData(int i) const
{
    const markdown::BlockEntry &e = m_doc.at(i);
    RowState &st = stateFor(e.uid);
    const auto model = calc::parseTable(e.body);
    if (!model) {
        st.resultsUseScope = false;
        st.resultsUseRefs = false;
        return {};
    }
    // Only formula cells read the variables above the table: no page scope for a table without.
    const auto isFormula = [](const QString &cell) { return QStringView(cell).trimmed().startsWith(u'='); };
    const bool formulas = std::ranges::any_of(
            model->rows, [&isFormula](const QStringList &row) { return std::ranges::any_of(row, isFormula); });
    const calc::TableEval eval = formulas ? calc::evaluateTable(*model, calcLocale(), *scopeFor(i))
                                          : calc::evaluateTable(*model, calcLocale());
    // Cells are inline Markdown (bold, links, tags, chips): rendered like paragraphs, cached by
    // their text until the rendering changes (theme, index, language, today). A cell with an
    // inline calculation also depends on the variables above the table: never cached, and the
    // table is recomputed when they may have changed (a new calc epoch). A cell with a block
    // reference shows that block's text: never cached, the table follows every page change.
    st.resultsUseScope = formulas || hasInlineCalc(e.body);
    st.resultsUseRefs = hasBlockRef(e.body);
    // (The reads of cells cached by text stay with them: kept and cleared with cellHtml.)
    const Recording recording(*this, &st.tableReads);
    std::optional<markdown::InlineRenderer> renderer;
    const auto cellHtml = [&](const QString &cell) -> QString {
        if (QStringView(cell).trimmed().isEmpty())
            return {};
        const bool live = hasInlineCalc(cell) || hasBlockRef(cell);
        const auto cached = live ? st.cellHtml.constEnd() : st.cellHtml.constFind(cell);
        if (cached != st.cellHtml.constEnd())
            return *cached;
        if (!renderer) {
            markdown::RenderContext ctx = renderContext(i);
            ctx.hideTransclusions = false; // no embed frames in cells: placeholder links
            ctx.dateLinks = true;          // ranges in the cell's text (PageController::tableCellChip)
            ctx.dayLinks = false;          // [[2026-10-20]] stays a page link (its link menu)
            renderer.emplace(std::move(ctx));
        }
        const QString html = renderer->renderBlock(cell, BlockKind::Paragraph);
        if (!live)
            st.cellHtml.insert(cell, html);
        return html;
    };
    QVariantList aligns;
    for (const calc::TableAlign a : model->aligns)
        aligns.append(alignName(a));
    // A cell's `<br>` breaks its line (tableCellLines): a header shows its lines one under the
    // other (the header row grows, up to three lines: `headerLines`), a body cell one after
    // another on its one line.
    const auto linesHtml = [&cellHtml](const QStringList &lines, const QString &separator) {
        QStringList parts;
        parts.reserve(lines.size());
        for (const QString &line : lines)
            parts.append(cellHtml(line));
        return parts.join(separator);
    };
    QVariantList headerHtml;
    int headerLines = 1;
    for (const QString &h : model->header) {
        const QStringList lines = tableCellLines(h);
        headerLines = std::max(headerLines, int(std::min<qsizetype>(lines.size(), 3)));
        headerHtml.append(lines.size() > 1 ? linesHtml(lines, u"<br/>"_s) : cellHtml(h));
    }
    QVariantList rows;
    rows.reserve(model->rows.size());
    for (qsizetype r = 0; r < model->rows.size(); ++r) {
        QVariantList cells;
        cells.reserve(model->header.size());
        for (qsizetype c = 0; c < model->header.size(); ++c) {
            const QString cell = model->rows.at(r).value(c);
            const bool formula = isFormula(cell);
            const QString display = formula ? eval.values.value(r).value(c, cell) : cell;
            const QString error = eval.errors.value(r).value(c);
            // Formula results (and errors) are values, not Markdown.
            const QStringList lines = formula || !error.isEmpty() ? QStringList{} : tableCellLines(cell);
            const QString html = formula || !error.isEmpty() ? markdown::InlineRenderer::escape(display)
                                 : lines.size() > 1           ? linesHtml(lines, u" "_s)
                                                              : cellHtml(cell);
            cells.append(QVariantMap{{u"text"_s, cell},
                                     {u"display"_s, display},
                                     {u"html"_s, html},
                                     {u"plain"_s, formula ? display : detail::richTextToPlain(html)},
                                     {u"error"_s, error},
                                     {u"formula"_s, formula}});
        }
        rows.append(QVariant(cells));
    }
    // The view's filters (docs/SYNTAX.md §9): which rows pass them.
    QStringList filters = st.tableFilters;
    filters.resize(model->header.size());
    calc::TableSortOptions sortOptions;
    sortOptions.locale = calcLocale();
    sortOptions.today = m_today.isValid() ? m_today : QDate::currentDate();
    const QList<bool> passing = calc::tableRowsShown(*model, eval, filters, sortOptions);
    QVariantList shown;
    shown.reserve(passing.size());
    for (const bool passes : passing)
        shown.append(passes);
    return {{u"header"_s, QVariant(QStringList(model->header))},
            {u"headerHtml"_s, headerHtml},
            {u"headerLines"_s, headerLines},
            {u"aligns"_s, aligns},
            {u"rows"_s, rows},
            {u"filters"_s, filters},
            {u"filtering"_s, st.tableFiltering},
            {u"shown"_s, shown},
            {u"shownCount"_s, int(std::ranges::count(passing, true))}};
}

namespace {

/// What a chart counts of a query's result (QueryHost::runQuery): each group's items, without
/// `group:` the items of each page.
chart::QueryCounts queryCounts(const QVariantMap &result)
{
    chart::QueryCounts out;
    if (!result.value(u"ok"_s).toBool()) {
        out.error = result.value(u"error"_s).toString();
        if (out.error.isEmpty())
            out.error = BlockListModel::tr("no results are available here.");
        return out;
    }
    const QVariantList groups = result.value(u"groups"_s).toList();
    if (!groups.isEmpty()) {
        for (const QVariant &g : groups) {
            const QVariantMap group = g.toMap();
            out.groups.append({group.value(u"label"_s).toString(), double(group.value(u"items"_s).toList().size())});
        }
        return out;
    }
    QHash<QString, qsizetype> at;
    const QVariantList items = result.value(u"items"_s).toList();
    for (const QVariant &item : items) {
        const QString title = item.toMap().value(u"title"_s).toString();
        if (const auto it = at.constFind(title); it != at.constEnd()) {
            out.groups[*it].second += 1;
        } else {
            at.insert(title, out.groups.size());
            out.groups.append({title, 1.0});
        }
    }
    return out;
}

} // namespace

QVariantMap BlockListModel::computeChartData(int i) const
{
    const markdown::BlockEntry &e = m_doc.at(i);
    const BlockShape s = shapeOf(e);
    QVariantMap out{{u"ok"_s, false}};
    const chart::SpecResult spec = chart::parseSpec(s.editText);
    if (spec.error) {
        out.insert(u"error"_s, spec.error->message());
        return out;
    }
    const bool query = spec.spec.source == chart::SourceKind::Query;
    out.insert(u"query"_s, query);
    chart::PageSources page = chart::pageSources(text(), e.line, calcLocale());
    if (query) {
        if (auto *queries = qobject_cast<QueryHost *>(m_host.data())) {
            const QString path = m_path;
            page.runQuery = [queries, path](const QString &source) {
                return queryCounts(queries->runQuery(source, path));
            };
        }
    }
    const chart::DataResult data = chart::resolveData(spec.spec, page);
    if (data.error) {
        out.insert(u"error"_s, data.error->message());
        return out;
    }
    QVariantList series;
    for (const chart::Series &serie : data.data.series) {
        QVariantList values;
        values.reserve(serie.values.size());
        for (const double v : serie.values)
            values.append(std::isfinite(v) ? QVariant(v) : QVariant()); // a gap: null (NaN never compares equal)
        series.append(QVariantMap{{u"name"_s, serie.name}, {u"values"_s, values}});
    }
    out.insert(u"ok"_s, true);
    out.insert(u"labels"_s, data.data.labels);
    out.insert(u"labelsName"_s, data.data.labelsName);
    out.insert(u"series"_s, series);
    return out;
}

markdown::RenderedText BlockListModel::tableCellText(int row, const QString &cell) const
{
    const int i = docIndexOfRow(row);
    if (i < 0 || QStringView(cell).trimmed().isEmpty())
        return {};
    // (computeTableData()'s renderer of cells.)
    markdown::RenderContext ctx = renderContext(i);
    ctx.hideTransclusions = false;
    ctx.dateLinks = true;
    ctx.dayLinks = false;
    return markdown::InlineRenderer(std::move(ctx)).renderBlockRuns(cell, BlockKind::Paragraph);
}

bool BlockListModel::updateTable(RowState &st, int docIndex)
{
    QVariantMap table = computeTableData(docIndex); // sets resultsUseScope / resultsUseRefs
    st.resultsValid = true;
    st.resultsEpoch = m_calcEpoch;
    if (table == st.tableData)
        return false;
    st.tableData = std::move(table);
    return true;
}

bool BlockListModel::updateChart(RowState &st, int docIndex, const QString &source)
{
    QVariantMap chart = computeChartData(docIndex);
    st.chartValid = true;
    st.chartSource = source;
    if (chart == st.chartData)
        return false;
    st.chartData = std::move(chart);
    return true;
}

void BlockListModel::refreshTable(int row)
{
    const int i = docIndexOfRow(row);
    if (i >= 0 && cachedShape(row).view == BlockView::Table && updateTable(stateFor(m_rows.at(row)), i))
        emitRowsChanged({row}, {TableDataRole});
}

void BlockListModel::setTableFilter(int row, int column, const QString &text)
{
    if (row < 0 || row >= m_rows.size() || column < 0 || column > 1000)
        return;
    RowState &st = stateFor(m_rows.at(row));
    if (st.tableFilters.size() <= column)
        st.tableFilters.resize(column + 1);
    if (st.tableFilters.at(column) == text && st.tableFiltering)
        return;
    st.tableFilters[column] = text;
    st.tableFiltering = true;
    refreshTable(row);
}

void BlockListModel::setTableFilterOpen(int row, bool open)
{
    if (row < 0 || row >= m_rows.size())
        return;
    RowState &st = stateFor(m_rows.at(row));
    if (st.tableFiltering == open && (open || st.tableFilters.isEmpty()))
        return;
    st.tableFiltering = open;
    if (!open)
        st.tableFilters.clear();
    refreshTable(row);
}

const VaultConfig &BlockListModel::vaultConfig() const
{
    if (!m_config) {
        m_configSource = m_host ? m_host->vaultConfig() : QVariantMap();
        m_config = vaultConfigFromMap(m_configSource);
    }
    return *m_config;
}

namespace {

/// RenderContext::resolveLinkPart through the host (EditorHost::linkPart()): the path parts of
/// [[A/B/C]] in every rendered text of the editor (blocks, table cells, property values, embeds,
/// query results). Without a host every part is new.
std::function<markdown::LinkPartTarget::Kind(const QString &, int)> linkPartResolver(const QPointer<EditorHost> &host,
                                                                                     const QString &path)
{
    return [host, path](const QString &target, int part) {
        const auto p = host ? linkPartFromMap(host->linkPart(target, part, path)) : std::nullopt;
        return p ? p->kind : markdown::LinkPartTarget::Kind::New;
    };
}

/// RenderContext::pageIcon through the host: the icon of the page a link on `path` leads to
/// (EditorHost::pageIcon()); none without a host.
std::function<markdown::PageIcon(const QString &)> pageIconResolver(const QPointer<EditorHost> &host,
                                                                    const QString &path)
{
    return [host, path](const QString &target) -> markdown::PageIcon {
        if (!host)
            return {};
        const QString resolved = host->resolveLink(target, path);
        return resolved.isEmpty() ? markdown::PageIcon() : host->pageIcon(resolved);
    };
}

} // namespace

struct BlockListModel::ReadContexts {
    std::optional<markdown::RenderContext> own;
    QHash<QString, markdown::RenderContext> foreign;
};

void BlockListModel::recordReads(markdown::RenderContext &ctx, const QString &path, bool own) const
{
    const std::shared_ptr<RenderReads *> slot = m_recording;
    const QPointer<EditorHost> host = m_host;
    // (Called only while a recording is on: *slot is set.)
    const auto record = [slot, path, own](RenderRead::Kind kind, const QString &target, const QString &id,
                                          const QString &note, QString value) {
        const QString key = QString::number(int(kind)) + (own ? u"o"_s : u"f"_s) + path + u'\n' + target + u'\n' + id;
        (*slot)->insert(key, RenderRead{kind, own, path, target, id, note, std::move(value)});
    };
    if (ctx.pageIcon) {
        ctx.pageIcon = [slot, host, path, record, inner = std::move(ctx.pageIcon)](const QString &target) {
            const markdown::PageIcon icon = inner(target);
            if (*slot && host) {
                // (An unresolved link has no icon until names change: everything renders again then.)
                const QString note = host->resolveLink(target, path);
                if (!note.isEmpty())
                    record(RenderRead::Icon, target, QString(), note, iconValue(icon));
            }
            return icon;
        };
    }
    if (ctx.linkedBlockText) {
        ctx.linkedBlockText = [slot, record, inner = std::move(ctx.linkedBlockText)](const QString &target,
                                                                                     const QString &id) {
            std::optional<QString> text = inner(target, id);
            if (*slot)
                record(RenderRead::LinkedBlock, target, id, QString(), textValue(text));
            return text;
        };
    }
    if (ctx.blockText) {
        ctx.blockText = [slot, record, inner = std::move(ctx.blockText)](const QString &id) {
            std::optional<QString> text = inner(id);
            if (*slot)
                record(RenderRead::BlockText, id, QString(), QString(), textValue(text));
            return text;
        };
    }
    if (ctx.macro) {
        ctx.macro = [slot, record, inner = std::move(ctx.macro)](const markdown::MacroSpan &macro) {
            markdown::MacroView view = inner(macro);
            if (*slot)
                record(RenderRead::Macro, macro.extension + u'/' + macro.name, macro.arguments, QString(),
                       macroValue(view));
            return view;
        };
    }
    if (ctx.inlineQuery) {
        ctx.inlineQuery = [slot, record, inner = std::move(ctx.inlineQuery)](const QString &expr) {
            std::optional<markdown::InlineQueryView> view = inner(expr);
            if (*slot)
                record(RenderRead::InlineQuery, expr, QString(), QString(), inlineQueryValue(view));
            return view;
        };
    }
    if (ctx.taskDependency) {
        ctx.taskDependency = [slot, record, inner = std::move(ctx.taskDependency)](const QString &id) {
            std::optional<markdown::TaskDependencyView> dep = inner(id);
            if (*slot)
                record(RenderRead::TaskDependency, id, QString(), QString(), dependencyValue(dep));
            return dep;
        };
    }
}

bool BlockListModel::readsChanged(const RenderReads &reads, const QSet<QString> &notes, ReadContexts &contexts,
                                  bool macrosOnly) const
{
    for (const RenderRead &read : reads) {
        if (macrosOnly && read.kind != RenderRead::Macro)
            continue;
        // A page's icon is in its own text; the texts of blocks and tasks are asked for again
        // (a block may have moved to another note, a task id be taken by another one).
        if (read.kind == RenderRead::Icon && !notes.contains(read.note))
            continue;
        const markdown::RenderContext *ctx = nullptr;
        if (read.own) {
            if (!contexts.own)
                contexts.own = renderContext(0);
            ctx = &*contexts.own;
        } else {
            auto it = contexts.foreign.find(read.fromPath);
            if (it == contexts.foreign.end())
                it = contexts.foreign.insert(read.fromPath, renderContextFor(read.fromPath, QString(), 0));
            ctx = &*it;
        }
        QString now;
        switch (read.kind) {
        case RenderRead::Icon:
            now = iconValue(ctx->pageIcon ? ctx->pageIcon(read.target) : markdown::PageIcon());
            break;
        case RenderRead::LinkedBlock:
            now = textValue(ctx->linkedBlockText ? ctx->linkedBlockText(read.target, read.id) : std::nullopt);
            break;
        case RenderRead::BlockText: now = textValue(ctx->blockText ? ctx->blockText(read.target) : std::nullopt); break;
        case RenderRead::TaskDependency:
            now = dependencyValue(ctx->taskDependency ? ctx->taskDependency(read.target) : std::nullopt);
            break;
        case RenderRead::InlineQuery:
            now = inlineQueryValue(ctx->inlineQuery ? ctx->inlineQuery(read.target) : std::nullopt);
            break;
        case RenderRead::Macro: {
            markdown::MacroSpan macro;
            macro.extension = read.target.section(u'/', 0, 0);
            macro.name = read.target.section(u'/', 1);
            macro.arguments = read.id;
            now = ctx->macro ? macroValue(ctx->macro(macro)) : QString();
            break;
        }
        }
        if (now != read.value)
            return true;
    }
    return false;
}

QString BlockListModel::linkUrlAt(int row, const QString &text, int position) const
{
    const int docIndex = docIndexOfRow(row);
    if (docIndex < 0)
        return {};
    return markdown::InlineRenderer(renderContext(docIndex)).linkUrlAt(text, position);
}

markdown::RenderContext BlockListModel::baseRenderContext(const QString &path) const
{
    markdown::RenderContext ctx;
    ctx.today = m_today;
    ctx.locale = m_locale;
    ctx.palette = m_palette;
    ctx.linkTitle = markdown::journalLinkTitle(vaultConfig(), ctx.locale, m_today); // [[2026-10-13]]: "Tue, Oct 13"
    ctx.taskCheckbox = false;
    // Embedded pages, sections and blocks are shown in frames: the delegate's (`transclusions`),
    // nested ones in rows of their transclusion.
    ctx.hideTransclusions = true;
    // Date, 🔁 and priority chips have a menu (PageController::dateChip, tokenChipIn: ranges in the
    // block's body).
    ctx.dateLinks = true;
    const QPointer<EditorHost> host = m_host;
    if (host) {
        ctx.resolvePage = [host, path](const QString &target) -> std::optional<QString> {
            if (!host)
                return target;
            const QString resolved = host->resolveLink(target, path);
            if (resolved.isEmpty())
                return std::nullopt;
            return resolved;
        };
    }
    ctx.resolveLinkPart = linkPartResolver(host, path);
    ctx.pageIcon = pageIconResolver(host, path);
    ctx.taskDependency = taskDependencyResolver(host ? host->taskIndex() : nullptr); // ⛔ id chips
    return ctx;
}

markdown::RenderContext BlockListModel::renderContext(int docIndex) const
{
    markdown::RenderContext ctx = baseRenderContext(m_path);
    ctx.dayLinks = true; // links to days of the journal ([[2026-10-20]]) have a menu too
    ctx.journalConfig = vaultConfig();
    const QPointer<EditorHost> host = m_host;
    const QString path = m_path;
    ctx.blockText = [this, host](const QString &id) -> std::optional<QString> {
        for (int k = 0; k < m_doc.count(); ++k) {
            if (m_doc.at(k).blockId == id)
                return plainTextOf(m_doc.at(k), 120);
        }
        if (host) {
            const QString t = host->blockText(id);
            if (!t.isEmpty())
                return t;
        }
        return std::nullopt;
    };
    // [[Page#^id]]: the block of that page — this one's live text, another's from the index.
    ctx.linkedBlockText = [this, host, path](const QString &target, const QString &id) -> std::optional<QString> {
        const QString resolved = target.isEmpty() || !host ? QString() : host->resolveLink(target, path);
        QString t;
        if (target.isEmpty() || (!path.isEmpty() && resolved == path)) {
            for (int k = 0; k < m_doc.count(); ++k) {
                if (m_doc.at(k).blockId == id)
                    return plainTextOf(m_doc.at(k), 120);
            }
            t = host ? host->blockText(id) : QString(); // moved to another page
        } else if (!resolved.isEmpty()) {
            t = host->linkedBlockText(resolved, id);
        }
        if (t.isEmpty())
            return std::nullopt;
        return t;
    };
    // Inline calculations see the variables above the block (the context is used right away).
    const calc::CalcLocale locale = calcLocale();
    auto scope = std::make_shared<std::shared_ptr<const calc::Scope>>();
    ctx.inlineCalc = [this, scope, docIndex, locale](const QString &expr) -> QString {
        if (!*scope)
            *scope = scopeFor(docIndex);
        const calc::CalcLineResult r = calc::evaluateInline(expr, **scope, locale);
        if (r.hasValue())
            return r.value;
        return r.hasError() ? markdown::InlineCalcError.toString() : QString();
    };
    // Inline Dataview queries, when the calculator has no value: the host's index.
    ctx.inlineQuery = [host, path](const QString &expr) { return inlineQueryOf(host.data(), path, expr); };
    // Macros of extensions (docs/SYNTAX.md §13 "Macros"): what the host computed for this note.
    if (host && host->rendersMacros()) {
        ctx.macro = [host, path](const markdown::MacroSpan &macro) {
            return host ? host->macroView(macro, path)
                        : markdown::MacroView{markdown::MacroView::State::Pending, {}, {}};
        };
    }
    recordReads(ctx, m_path, true);
    return ctx;
}

markdown::RenderContext BlockListModel::renderContextFor(const QString &path, const QString &content, int line) const
{
    markdown::RenderContext ctx = baseRenderContext(path);
    const QPointer<EditorHost> host = m_host;
    if (host) {
        ctx.blockText = [host](const QString &id) -> std::optional<QString> {
            const QString t = host ? host->blockText(id) : QString();
            if (t.isEmpty())
                return std::nullopt;
            return t.simplified();
        };
        ctx.linkedBlockText = [host, path](const QString &target, const QString &id) -> std::optional<QString> {
            const QString resolved = !host ? QString() : target.isEmpty() ? path : host->resolveLink(target, path);
            const QString t = resolved.isEmpty() ? QString() : host->linkedBlockText(resolved, id);
            if (t.isEmpty())
                return std::nullopt;
            return t.simplified();
        };
    }
    const calc::CalcLocale locale = calcLocale();
    auto scope = std::make_shared<std::optional<calc::Scope>>();
    ctx.inlineCalc = [scope, content, line, locale](const QString &expr) -> QString {
        if (!scope->has_value())
            *scope = calc::pageScope(content, line, locale);
        const calc::CalcLineResult r = calc::evaluateInline(expr, **scope, locale);
        if (r.hasValue())
            return r.value;
        return r.hasError() ? markdown::InlineCalcError.toString() : QString();
    };
    ctx.inlineQuery = [host, path](const QString &expr) { return inlineQueryOf(host.data(), path, expr); };
    if (host && host->rendersMacros()) {
        ctx.macro = [host, path](const markdown::MacroSpan &macro) {
            return host ? host->macroView(macro, path)
                        : markdown::MacroView{markdown::MacroView::State::Pending, {}, {}};
        };
    }
    recordReads(ctx, path, false);
    return ctx;
}

const QList<markdown::HtmlSourceAnchor> &BlockListModel::anchorsAt(int i) const
{
    RowState &st = stateFor(m_doc.at(i).uid);
    if (st.htmlValid && st.anchorsHtml.isSharedWith(st.html))
        return st.anchors;
    // Rendered again with the source anchors (the HTML is the same).
    st.htmlValid = false;
    markdown::TracedHtml traced;
    renderHtml(i, &traced);
    st.anchors = std::move(traced.anchors);
    st.anchorsHtml = st.html;
    return st.anchors;
}

std::shared_ptr<const markdown::RenderedText> BlockListModel::renderedTextAt(int i) const
{
    RowState &st = stateFor(m_doc.at(i).uid);
    if (st.htmlValid && st.runs && st.runsHtml.isSharedWith(st.html))
        return st.runs;
    const QList<markdown::HtmlSourceAnchor> &anchors = anchorsAt(i);
    markdown::RenderedText runs = markdown::renderedTextFromHtml(st.html, anchors);
    // The same text again keeps its object: a view sees no change.
    if (!st.runs || *st.runs != runs)
        st.runs = std::make_shared<const markdown::RenderedText>(std::move(runs));
    st.runsHtml = st.html;
    return st.runs;
}

QString BlockListModel::renderHtml(int i, markdown::TracedHtml *traced) const
{
    const markdown::BlockEntry &e = m_doc.at(i);
    RowState &st = stateFor(e.uid);
    if (st.htmlValid)
        return st.html;
    const BlockShape s = shapeOf(e);
    st.htmlReads.clear();
    const Recording recording(*this, &st.htmlReads);
    const markdown::InlineRenderer renderer(renderContext(i));
    int offset = 0;
    QString html;
    if (traced) {
        *traced = detail::renderBodyTraced(e, s, renderer, &offset);
        html = traced->html;
    } else {
        html = detail::renderBodyHtml(e, s, renderer, &offset);
    }
    if (e.taskStatus) {
        // After the text: the subtask progress "3/5" and the clocked time (docs/UI.md).
        const markdown::SubtaskProgress progress = subtaskProgressAt(i);
        st.htmlProgress = progress;
        const markdown::Logbook book = markdown::readLogbook(e.body);
        const markdown::ClockEntry *running = book.running();
        const QString chips =
                markdown::taskChipsHtml(progress.done, progress.total, markdown::clockedSeconds(book.clocks),
                                        running ? running->start : QDateTime(), m_palette, m_locale);
        if (!chips.isEmpty()) {
            html += u' ' + chips;
            if (traced)
                traced->append(QString(u' ' + chips));
        }
    }
    st.html = html;
    st.htmlValid = true;
    st.renderOffset = offset;
    // ((id)) and [[…#^id]] show the text of their block, which may be on this page.
    st.dependsOnRefs = hasBlockRef(e.body);
    st.dependsOnCalc = hasInlineCalc(e.body);
    st.htmlCalcEpoch = m_calcEpoch;
    if (st.dependsOnCalc)
        m_hasCalcConsumers = true;
    if (st.dependsOnRefs || st.dependsOnCalc)
        m_dependents.insert(e.uid);
    return html;
}

markdown::SubtaskProgress BlockListModel::subtaskProgressAt(int i) const
{
    markdown::SubtaskProgress out;
    const int depth = m_doc.at(i).depth;
    if (m_doc.at(i).kind != BlockKind::ListItem)
        return out;
    // The list items after it that are deeper: its descendants (document order).
    for (int k = i + 1; k < m_doc.count(); ++k) {
        const markdown::BlockEntry &c = m_doc.at(k);
        if (c.kind != BlockKind::ListItem || c.depth <= depth)
            break;
        if (!c.taskStatus)
            continue;
        if (*c.taskStatus == TaskStatus::Done)
            ++out.done;
        if (*c.taskStatus != TaskStatus::Cancelled)
            ++out.total;
    }
    return out;
}

// --- Calculations ------------------------------------------------------------------------------

calc::CalcLocale BlockListModel::calcLocale() const
{
    return m_locale;
}

std::shared_ptr<const calc::Scope> BlockListModel::scopeFor(int i) const
{
    // calc::pageScope(text(), line, locale) without comparing the page text per call: one
    // PageCalc per text revision, and the scope kept per block while the epoch lasts.
    const markdown::BlockEntry &e = m_doc.at(i);
    const auto it = m_state.find(e.uid); // never inserts: callers hold references into m_state
    if (it != m_state.end() && it->scope && it->scopeEpoch == m_calcEpoch)
        return it->scope;
    if (!m_pageCalc)
        m_pageCalc = std::make_shared<const calc::PageCalc>(text(), calcLocale());
    auto scope = std::make_shared<const calc::Scope>(m_pageCalc->scopeAt(e.line));
    if (it != m_state.end()) {
        it->scope = scope;
        it->scopeEpoch = m_calcEpoch;
    }
    return scope;
}

void BlockListModel::calcContentChanged()
{
    ++m_calcEpoch;
    m_pageCalc.reset();
    m_calcFlags.clear();
    m_calcFlagsValid = false;
}

void BlockListModel::analyseCalc()
{
    m_calcFlags.clear();
    m_calcFlags.reserve(m_doc.count());
    m_calcFlagsValid = true;
    const QString content = text();
    const QStringView all(content);
    const int count = m_doc.count();
    // What each block's own text can do (kept until the block changes).
    bool anyFences = false;
    for (int i = 0; i < count; ++i) {
        RowState &st = stateFor(m_doc.at(i).uid);
        if (!st.calcTextValid) {
            const QString own = m_doc.blockSource(i);
            st.calcInert = calcInert(own) && calcInert(m_doc.at(i).trailing);
            st.calcFences = hasFence(own);
            st.calcTextValid = true;
        }
        anyFences = anyFences || st.calcFences;
    }
    // Regions whose every line matters to calc::PageCalc, in order, inclusive line ranges: the
    // frontmatter as PageCalc reads it ("---" on the first line up to the first "---" / "..."
    // line) and the calc fences of the body after it; a fence left open runs to the end (End).
    constexpr qsizetype End = std::numeric_limits<qsizetype>::max();
    struct Region {
        qsizetype first = 0;
        qsizetype last = 0;
    };
    QList<Region> regions;
    qsizetype bodyStart = 0;
    const QStringView firstLine = all.first(lineEnd(all, 0));
    if (firstLine.trimmed() == u"---") {
        for (qsizetype at = nextLine(all, firstLine.size()), n = 1; at <= all.size(); ++n) {
            const qsizetype end = lineEnd(all, at);
            const QStringView l = all.sliced(at, end - at);
            if ((l.startsWith(u"---") || l.startsWith(u"...")) && l.sliced(3).trimmed().isEmpty()) {
                regions.append({0, n});
                bodyStart = n + 1;
                break;
            }
            at = nextLine(all, end);
        }
    }
    // The calc fences (calc::findCalcBlocks, the fences PageCalc reads) depend only on the lines
    // with fence characters: no other line opens or closes one. Those lines of the body, in
    // order, with their line numbers (line 0 from the text itself: it may start with a BOM).
    if (anyFences) {
        QString fenceText;
        QList<qsizetype> fenceLines;
        for (int i = 0; i < count; ++i) {
            if (!stateFor(m_doc.at(i).uid).calcFences)
                continue;
            const QString own = m_doc.blockSource(i);
            qsizetype n = m_doc.at(i).line;
            for (qsizetype at = 0; at <= own.size(); ++n) {
                const qsizetype end = lineEnd(own, at);
                const QStringView l = n == 0 ? firstLine : QStringView(own).sliced(at, end - at);
                if (n >= bodyStart && hasFence(l)) {
                    if (!fenceLines.isEmpty())
                        fenceText += u'\n';
                    fenceText += l;
                    fenceLines.append(n);
                }
                at = nextLine(own, end);
            }
        }
        const QList<calc::CalcBlock> blocks = calc::findCalcBlocks(fenceText);
        for (const calc::CalcBlock &b : blocks)
            regions.append({fenceLines.at(b.startLine), b.closed ? fenceLines.at(b.endLine) : End});
    }
    // Every block (its own lines and the blank lines after it) against the regions.
    qsizetype r = 0;
    for (int i = 0; i < count; ++i) {
        const markdown::BlockEntry &e = m_doc.at(i);
        const qsizetype first = e.line;
        const qsizetype last = i + 1 < count ? qsizetype(m_doc.at(i + 1).line) - 1 : End - 1;
        while (r < regions.size() && regions[r].last < first)
            ++r;
        qsizetype k = r; // the last region starting within the block
        while (k + 1 < regions.size() && regions[k + 1].first <= last)
            ++k;
        CalcFlags f;
        const bool inRegion = r < regions.size() && regions[r].first <= last;
        f.sensitive = inRegion || !stateFor(e.uid).calcInert;
        f.openAfter = k < regions.size() && regions[k].first <= last && regions[k].last > last;
        m_calcFlags.insert(e.uid, f);
    }
}

void BlockListModel::ensureEmbeds(int row) const
{
    const int i = docIndexOfRow(row);
    if (i < 0)
        return;
    RowState &st = stateFor(m_rows[row]);
    if (st.embedsValid)
        return;
    st.embedsValid = true;
    st.embeds.clear();
    st.onlyEmbeds = false;
    const markdown::BlockEntry &e = m_doc.at(i);
    const BlockView view = cachedShape(row).view;
    if (!showsEmbeds(view))
        return;
    st.onlyEmbeds =
            view == BlockView::Text && (e.body.contains(u"![") || e.body.contains(u"!((")) && onlyEmbeds(e.body, true);
    QList<Embed> embeds = embedsOf(e.body);
    // Page embeds of Obsidian Excalidraw plugin drawings (`![[Plan]]`, the plugin's files without
    // ".excalidraw" in their name): their drawings, after the attachments.
    QSet<qsizetype> pageDrawings;
    if (m_host && e.body.contains(u"![["_s)) {
        const QList<Transclusion> pages = transclusionsOf(e.body);
        for (const Transclusion &t : pages) {
            if (!drawingPageOf(t).isEmpty()) {
                pageDrawings.insert(embeds.size());
                embeds.append(
                        Embed{.target = t.target, .alt = t.display, .image = false, .web = false, .fragment = {}});
            }
        }
    }
    if (embeds.isEmpty())
        return;
    QString attachments = u"assets"_s;
    if (m_host) {
        const QString folder = m_host->vaultConfig().value(u"attachmentsFolder"_s).toString();
        if (!folder.isEmpty())
            attachments = folder;
    }
    for (qsizetype k = 0; k < embeds.size(); ++k) {
        const Embed &em = embeds.at(k);
        if (em.web) {
            st.embeds.append(webEmbed(em));
            continue;
        }
        QUrl url;
        // A picture has its size from the start (the file's header, picturesize.h): one that took
        // its size only when it had loaded made its block, and every block below it, move while
        // the page scrolled.
        QSize size;
        // A picture whose format this device has no decoder for (WebP, AVIF without Qt's image
        // plugins) is named as such instead of failing to load (EmbedView).
        bool decodable = em.image;
        QString path; // the attachment's vault path
        // A drawing (docs/SYNTAX.md §2 "Drawings": an SVG, a `.excalidraw` scene, an Obsidian
        // Excalidraw plugin file — `![[x.excalidraw]]` resolves to `x.excalidraw.md` when there is
        // no `x.excalidraw`): a click opens the drawing editor at `path`; its preview in the light
        // and the dark theme (EmbedView picks one by the app's theme), sized as the provider draws
        // it (an SVG by its root, the others by their scene: EditorHost::drawingSize).
        bool drawing = false;
        if (m_host) {
            path = m_host->resolveLink(em.target, m_path);
            const bool found = !path.isEmpty();
            if (path.isEmpty()) {
                const QString decoded = QUrl::fromPercentEncoding(em.target.toUtf8());
                path = decoded.contains(u'/') ? paths::normalize(decoded) : paths::join(attachments, decoded);
            }
            // A PDF (docs/UI.md "PDF viewer"): the thumbnail of its page as the host has it — never
            // its bytes (assetUrl(): a data: URL of the whole file in the browser).
            if (paths::isPdfPath(path) && !em.image) {
                st.embeds.append(pdfEmbed(em, path));
                continue;
            }
            // An Obsidian base (`![[Książki.base]]`, `#View`: docs/SYNTAX.md §10 "Obsidian Bases"):
            // its view, live (EmbedView's DatabaseView). One not in the notebook stays a chip (an
            // empty base would list every file).
            if (found && path.endsWith(u".base"_s, Qt::CaseInsensitive) && !em.image) {
                st.embeds.append(QVariantMap{{u"target"_s, em.target},
                                             {u"alt"_s, em.alt},
                                             {u"image"_s, false},
                                             {u"base"_s, true},
                                             {u"view"_s, em.fragment},
                                             {u"name"_s, paths::basename(path)},
                                             {u"path"_s, path},
                                             {u"drawing"_s, false}});
                continue;
            }
            // A sound or a video (docs/UI.md "Audio and video"): a player (MediaEmbedTile) that
            // asks for the file's URL itself when it plays — never its bytes here.
            if (paths::isMediaPath(path) && !em.image) {
                st.embeds.append(mediaEmbed(em, path));
                continue;
            }
            drawing = (em.image || isDrawingTarget(em.target) || pageDrawings.contains(k)) && m_host->isDrawing(path);
            // (A scene file is no picture: its preview is the drawing provider's, never a data:
            // URL of its bytes in the browser.)
            if (!drawing || path.endsWith(u".svg"_s, Qt::CaseInsensitive)) {
                url = m_host->assetUrl(path);
                if (em.image) {
                    decodable = m_host->canDecodePicture(path);
                    if (decodable)
                        size = m_host->assetPixelSize(path);
                }
            }
        }
        if (decodable && !size.isValid() && url.isLocalFile())
            size = localPictureSize(url.toLocalFile());
        QUrl darkUrl;
        if (drawing) {
            url = m_host->drawingUrl(path, false);
            darkUrl = m_host->drawingUrl(path, true);
            decodable = true;
            if (!path.endsWith(u".svg"_s, Qt::CaseInsensitive))
                size = m_host->drawingSize(path);
        }
        if (!size.isValid())
            size = QSize(0, 0);
        st.embeds.append(QVariantMap{{u"target"_s, em.target},
                                     {u"alt"_s, em.alt},
                                     {u"image"_s, em.image || drawing},
                                     {u"decodable"_s, decodable},
                                     {u"format"_s, em.image ? pictureFormatName(em.target) : QString()},
                                     {u"url"_s, url},
                                     {u"name"_s, paths::basename(em.target)},
                                     {u"path"_s, path},
                                     {u"drawing"_s, drawing},
                                     {u"darkUrl"_s, darkUrl},
                                     {u"width"_s, size.width()},
                                     {u"height"_s, size.height()}});
    }
}

QVariantMap BlockListModel::mediaEmbed(const Embed &em, const QString &path) const
{
    const media::TimeRange at = media::parseTimeFragment(em.fragment);
    return QVariantMap{{u"target"_s, em.target},
                       {u"alt"_s, em.alt},
                       {u"image"_s, false},
                       {u"media"_s, true},
                       {u"kind"_s, paths::isVideoPath(path) ? u"video"_s : u"audio"_s},
                       {u"start"_s, double(at.startMs)},
                       {u"end"_s, double(at.endMs)},
                       {u"name"_s, paths::basename(path.isEmpty() ? em.target : path)},
                       {u"path"_s, path},
                       {u"drawing"_s, false}};
}

QVariantMap BlockListModel::pdfEmbed(const Embed &em, const QString &path) const
{
    const int asked = markdown::pdfFragmentPage(em.fragment);
    const int page = std::max(1, asked);
    const QVariantMap thumb = m_host->pdfThumbnail(path, page);
    const QString state = thumb.value(u"state"_s, u"unsupported"_s).toString();
    return QVariantMap{{u"target"_s, em.target},
                       {u"alt"_s, em.alt},
                       {u"image"_s, false},
                       {u"pdf"_s, true},
                       {u"page"_s, page},
                       {u"viewable"_s, m_host->pdfViewable()},
                       {u"state"_s, state},
                       {u"url"_s, state == u"ready" ? thumb.value(u"url"_s).toUrl() : QUrl()},
                       {u"width"_s, thumb.value(u"width"_s).toInt()},
                       {u"height"_s, thumb.value(u"height"_s).toInt()},
                       {u"pages"_s, thumb.value(u"pages"_s).toInt()},
                       {u"pageWidth"_s, thumb.value(u"pageWidth"_s).toDouble()},
                       {u"pageHeight"_s, thumb.value(u"pageHeight"_s).toDouble()},
                       {u"error"_s, thumb.value(u"error"_s).toString()},
                       {u"locked"_s, thumb.value(u"locked"_s).toBool()},
                       {u"name"_s, paths::basename(path.isEmpty() ? em.target : path)},
                       {u"path"_s, path},
                       {u"drawing"_s, false}};
}

void BlockListModel::pdfThumbnailChanged(const QString &path)
{
    // As attachmentChanged(): only the rows whose embeds name the PDF compute them again.
    attachmentChanged(path);
}

QString BlockListModel::drawingPageOf(const Transclusion &t) const
{
    if (!m_host || t.kind != Transclusion::Kind::Page || t.blockRef || t.target.isEmpty())
        return {};
    const QString path = m_host->resolveLink(t.target, m_path);
    return !path.isEmpty() && path != m_path && paths::isMarkdown(path) && m_host->isDrawing(path) ? path : QString();
}

void BlockListModel::attachmentChanged(const QString &path)
{
    invalidateEmbeds([&path](const QVariantMap &embed) { return embed.value(u"path"_s).toString() == path; });
}

void BlockListModel::invalidateEmbeds(const std::function<bool(const QVariantMap &)> &shows)
{
    const auto showsOne = [&shows](const QVariant &embed) { return shows(embed.toMap()); };
    QList<int> rows;
    for (int row = 0; row < m_rows.size(); ++row) {
        RowState &st = stateFor(m_rows.at(row));
        // (Embeds not computed yet are computed when asked for, with the new state.)
        if (st.embedsValid && std::ranges::any_of(std::as_const(st.embeds), showsOne)) {
            st.embedsValid = false;
            rows.append(row);
        }
    }
    emitRowsChanged(rows, {EmbedsRole});
}

QVariantMap BlockListModel::webEmbed(const Embed &em) const
{
    // A picture from the internet: what the host has of it (EditorHost::webPicture) — the UI
    // shows a cached file only, never the URL itself.
    const QVariantMap picture = m_host ? m_host->webPicture(em.target) : QVariantMap{{u"state"_s, u"ask"_s}};
    const QString state = picture.value(u"state"_s, u"ask"_s).toString();
    const QUrl url = state == u"ready" ? picture.value(u"url"_s).toUrl() : QUrl();
    const QUrl web = webpicture::webUrl(em.target);
    QSize size(picture.value(u"width"_s).toInt(), picture.value(u"height"_s).toInt());
    // The format of the cached picture: the host's (a data: URL in the browser has no file name;
    // the web URL's ending says nothing — an SVG badge without ".svg"), else the file's suffix.
    QString format = picture.value(u"format"_s).toString();
    if (format.isEmpty() && url.isLocalFile())
        format = QFileInfo(url.toLocalFile()).suffix();
    const QString formatFile = u"picture."_s + format;
    const bool decodable = url.isEmpty() || (!format.isEmpty() && canDecodePictureFormat(formatFile));
    if (!url.isEmpty() && decodable && size.isEmpty() && url.isLocalFile())
        size = localPictureSize(url.toLocalFile());
    if (!size.isValid() || size.isEmpty())
        size = QSize(0, 0);
    return QVariantMap{{u"target"_s, em.target},
                       {u"alt"_s, em.alt},
                       {u"image"_s, true},
                       {u"web"_s, true},
                       {u"state"_s, state},
                       {u"error"_s, picture.value(u"error"_s).toString()},
                       {u"host"_s, web.host()},
                       {u"decodable"_s, decodable},
                       {u"format"_s, url.isEmpty() ? QString() : pictureFormatName(formatFile)},
                       {u"url"_s, url},
                       {u"name"_s, webpicture::displayName(web)},
                       {u"width"_s, size.width()},
                       {u"height"_s, size.height()}};
}

void BlockListModel::webPictureChanged(const QString &url)
{
    // By the pictures the rows show (their targets as parsed: `a\_b.png` names `a_b.png`).
    invalidateEmbeds([&url](const QVariantMap &embed) {
        return embed.value(u"web"_s).toBool() && (url.isEmpty() || embed.value(u"target"_s).toString() == url);
    });
}

QVariant BlockListModel::data(const QModelIndex &idx, int role) const
{
    if (!idx.isValid())
        return {};
    const int row = idx.row();
    const int i = docIndexOfRow(row);
    if (i < 0)
        return {};
    const markdown::BlockEntry &e = m_doc.at(i);
    const RowState &st = stateFor(e.uid);
    switch (role) {
    case Qt::DisplayRole:
    case PlainTextRole: return plainTextOf(e);
    case RawRole: return m_doc.blockSource(i);
    case BodyRole: return e.body;
    case EditTextRole: return cachedShape(row).editText;
    case EditOffsetRole: return cachedShape(row).editOffset;
    case HtmlRole: return renderHtml(i);
    case RenderedTextRole: return QVariant::fromValue(RenderedTextRef{renderedTextAt(i)});
    case TagTintRole: return tagStyleOf(e).tint;
    case TagTintModeRole: {
        const BlockTagStyle style = tagStyleOf(e);
        return style.tint.isEmpty() ? 0 : (style.fill ? 1 : 0) | (style.bar ? 2 : 0);
    }
    case DepthRole: return st.displayDepth;
    case DocDepthRole: return e.depth;
    case KindRole: return kindName(e.kind);
    case ViewRole: return viewName(cachedShape(row).view);
    case HeadingLevelRole: return cachedShape(row).headingLevel;
    case LangRole: return cachedShape(row).lang;
    case HasChildrenRole: return st.hasChildren;
    case CollapsedRole: return st.collapsed;
    case HiddenCountRole: return st.hiddenCount;
    case VisibleRole:
    case ShownRole: return st.visible;
    case TaskStatusRole: return taskStatusName(cachedShape(row).task);
    case TaskDatedRole: return cachedShape(row).task.has_value() && hasFilingDate(e.body);
    case BlockIdRole: return e.blockId;
    case IsEditingRole: return st.editing;
    case IsSelectedRole: return st.selected;
    case IsZoomRootRole: return st.zoomRoot;
    case CalcResultsRole: return st.calcResults;
    case TableDataRole: return st.tableData;
    case ChartDataRole: return st.chartData;
    case EmbedsRole: ensureEmbeds(row); return stateFor(e.uid).embeds;
    case OnlyEmbedsRole: ensureEmbeds(row); return stateFor(e.uid).onlyEmbeds;
    case PropertiesRole: ensureProperties(row); return stateFor(e.uid).properties;
    case PropertiesInfoRole: ensureProperties(row); return stateFor(e.uid).propertiesInfo;
    case QueryRole: {
        const BlockShape &shape = cachedShape(row);
        if (shape.view != BlockView::Query)
            return QVariantMap();
        // A Dataview query has no filters to show as chips: its results say it all. A CALENDAR is
        // a database view (a month).
        if (shape.lang == u"dataview")
            return QVariantMap{{u"filters"_s, QVariantList()},
                               {u"terms"_s, QStringList()},
                               {u"view"_s, dataview::isCalendarQuery(shape.editText) ? u"dataview"_s : QString()}};
        // A base is a database view; its YAML has no filters to show as chips.
        if (shape.lang == u"base")
            return QVariantMap{{u"filters"_s, QVariantList()}, {u"terms"_s, QStringList()}, {u"view"_s, u"base"_s}};
        return queryInfo(shape.editText);
    }
    case CalloutTypeRole: return cachedShape(row).calloutType;
    case CalloutFoldedRole: return cachedShape(row).calloutFolded;
    case LineRole: return e.line;
    case UidRole: return QString::number(e.uid);
    case TransclusionsRole: ensureTransclusions(row); return stateFor(e.uid).transclusions;
    case ListMarkerRole: return e.kind == BlockKind::ListItem ? e.prefix.trimmed() : QString();
    case PrevKindRole: return st.prevKind;
    case NoteModeOnlyRole: (void)cachedShape(row); return stateFor(e.uid).noteModeOnly;
    case SelectionEdgeRole: return selectionEdgeName(st.selectionEdge);
    case MarginTicksRole: return marginTicksVariant(marginTicksOf(e, cachedShape(row), m_today, m_locale));
    default: return {};
    }
}

int BlockListModel::visibleRowsBefore(int row) const
{
    return int(std::lower_bound(m_visibleRows.cbegin(), m_visibleRows.cend(), row) - m_visibleRows.cbegin());
}

int BlockListModel::visibleRowAt(int n) const
{
    return n >= 0 && n < m_visibleRows.size() ? m_visibleRows.at(n) : -1;
}

int BlockListModel::lineAt(int row) const
{
    if (docIndexOfRow(row) < 0)
        return -1;
    return data(index(row), LineRole).toInt();
}

QVariantMap BlockListModel::get(int row) const
{
    if (docIndexOfRow(row) < 0)
        return {};
    const QModelIndex idx = index(row);
    return {{u"view"_s, data(idx, ViewRole)},
            {u"kind"_s, data(idx, KindRole)},
            {u"taskStatus"_s, data(idx, TaskStatusRole)},
            {u"taskDated"_s, data(idx, TaskDatedRole)},
            {u"depth"_s, data(idx, DepthRole)},
            {u"hasChildren"_s, data(idx, HasChildrenRole)},
            {u"collapsed"_s, data(idx, CollapsedRole)},
            {u"hiddenCount"_s, data(idx, HiddenCountRole)},
            {u"visible"_s, data(idx, VisibleRole)},
            {u"blockId"_s, data(idx, BlockIdRole)},
            {u"headingLevel"_s, data(idx, HeadingLevelRole)},
            {u"plainText"_s, data(idx, PlainTextRole)},
            {u"editText"_s, data(idx, EditTextRole)},
            {u"listMarker"_s, data(idx, ListMarkerRole)},
            {u"html"_s, data(idx, HtmlRole)}};
}

QString BlockListModel::viewAt(int row) const
{
    return docIndexOfRow(row) < 0 ? QString() : viewName(cachedShape(row).view);
}

QString BlockListModel::kindAt(int row) const
{
    const int i = docIndexOfRow(row);
    return i < 0 ? QString() : kindName(m_doc.at(i).kind);
}

QString BlockListModel::taskStatusAt(int row) const
{
    return docIndexOfRow(row) < 0 ? QString() : taskStatusName(cachedShape(row).task);
}

QVariantList BlockListModel::marginTicksAt(int row) const
{
    return docIndexOfRow(row) < 0 ? QVariantList() : data(index(row), MarginTicksRole).toList();
}

QString BlockListModel::marginNamesAt(int row) const
{
    return marginTickNames(marginTicksAt(row));
}

// --- View state ------------------------------------------------------------------------------

void BlockListModel::setZoomUid(quint64 uid)
{
    if (m_zoomUid == uid)
        return;
    m_zoomUid = uid;
    refresh(false);
}

bool BlockListModel::isCollapsed(int row) const
{
    const RowState *st = stateOf(row);
    return st && st->collapsed;
}

void BlockListModel::setCollapsed(int row, bool collapsed)
{
    const quint64 uid = uidAt(row);
    if (!uid)
        return;
    if (collapsed)
        m_collapsed.insert(uid);
    else
        m_collapsed.remove(uid);
    refresh(false);
}

void BlockListModel::setCollapsedUids(const QSet<quint64> &uids)
{
    m_collapsed = uids;
    refresh(false);
}

void BlockListModel::setFoldingEnabled(bool enabled)
{
    if (m_foldingEnabled == enabled)
        return;
    m_foldingEnabled = enabled;
    refresh(false);
}

void BlockListModel::setEditingUid(quint64 uid)
{
    if (m_editingUid == uid)
        return;
    m_editingUid = uid;
    refresh(false);
}

void BlockListModel::setSelectedUids(const QSet<quint64> &uids)
{
    if (m_selectedUids == uids)
        return;
    m_selectedUids = uids;
    refresh(false);
}

bool BlockListModel::isRowSelected(int row) const
{
    const RowState *st = stateOf(row);
    return st && st->selected;
}

bool BlockListModel::isRowVisible(int row) const
{
    const RowState *st = stateOf(row);
    return st && st->visible;
}

int BlockListModel::nextVisibleRow(int row) const
{
    for (int r = row + 1; r < m_rows.size(); ++r) {
        if (isRowVisible(r))
            return r;
    }
    return -1;
}

int BlockListModel::previousVisibleRow(int row) const
{
    for (int r = std::min(row, int(m_rows.size())) - 1; r >= 0; --r) {
        if (isRowVisible(r))
            return r;
    }
    return -1;
}

int BlockListModel::firstVisibleRow() const
{
    return nextVisibleRow(-1);
}

int BlockListModel::lastVisibleRow() const
{
    return previousVisibleRow(int(m_rows.size()));
}

// --- Rendering context -------------------------------------------------------------------------

void BlockListModel::setHost(EditorHost *host)
{
    m_host = host;
    invalidateRendering();
}

void BlockListModel::setPalette(const markdown::Palette &palette)
{
    m_palette = palette;
    invalidateRendering();
}

void BlockListModel::setLocale(dates::UiLocale locale)
{
    if (m_locale == locale)
        return;
    m_locale = locale;
    calcContentChanged(); // numbers and value words are read in the page's language
    for (RowState &st : m_state) {
        st.calcResults.clear();
        st.tableData.clear();
        st.chartValid = false;
    }
    invalidateRendering();
    refresh(true);
}

void BlockListModel::setToday(QDate today)
{
    if (m_today == today)
        return;
    m_today = today;
    invalidateRendering();
}

void BlockListModel::ensureProperties(int row) const
{
    const int i = docIndexOfRow(row);
    if (i < 0)
        return;
    const markdown::BlockEntry &e = m_doc.at(i);
    RowState &st = stateFor(e.uid);
    if (st.propertiesValid)
        return;
    st.propertiesValid = true;
    st.properties.clear();
    st.propertiesInfo.clear();
    if (cachedShape(row).view != BlockView::Frontmatter)
        return;
    st.propertiesInfo = frontmatterPropertiesInfo(e.body);
    st.propertyReads.clear();
    const Recording recording(*this, &st.propertyReads);
    // Text values and list items are inline Markdown shown as rich text: links and tags work,
    // everything else is escaped (rendered like table cells).
    std::optional<markdown::InlineRenderer> renderer;
    const auto render = [&](const QString &text) -> QString {
        if (QStringView(text).trimmed().isEmpty())
            return {};
        if (!renderer) {
            markdown::RenderContext ctx = renderContext(i);
            ctx.hideTransclusions = false;
            ctx.dateLinks = false;
            ctx.dayLinks = false;
            renderer.emplace(std::move(ctx));
        }
        return renderer->renderBlock(text, BlockKind::Paragraph);
    };
    const QVariantList properties = frontmatterProperties(e.body);
    QVariantList out;
    out.reserve(properties.size());
    for (const QVariant &v : properties) {
        QVariantMap p = v.toMap();
        const QString type = p.value(u"type"_s).toString();
        const QString value = p.value(u"value"_s).toString();
        p.insert(u"html"_s, type == u"text" ? render(value) : markdown::InlineRenderer::escape(value));
        if (type == u"list") {
            const QStringList items = p.value(u"items"_s).toStringList();
            QStringList itemsHtml;
            itemsHtml.reserve(items.size());
            for (const QString &item : items)
                itemsHtml.append(render(item));
            p.insert(u"itemsHtml"_s, itemsHtml);
        }
        out.append(p);
    }
    st.properties = std::move(out);
}

void BlockListModel::syncIndexVersion()
{
    const VaultIndex *index = m_host ? m_host->taskIndex() : nullptr;
    m_indexSerial = index ? index->serial() : 0;
    m_indexVersion = index ? index->version() : -1;
}

void BlockListModel::invalidateRendering()
{
    m_config.reset(); // the journal file format may have changed (links to days)
    // What is rendered from now on reads the index as it is now (followIndex() asks again what
    // changes after this).
    syncIndexVersion();
    for (RowState &st : m_state) {
        st.htmlValid = false;
        st.embedsValid = false;
        st.transclusionsValid = false;
        st.propertiesValid = false; // links in values resolve differently
        st.cellHtml.clear();
        st.tableReads.clear();
    }
    // Table cells are rendered too (links resolve differently, other colours); charts: the index
    // may give a query other results, the language its messages.
    QList<int> tableRows;
    QList<int> chartRows;
    for (int row = 0; row < m_rows.size(); ++row) {
        const int i = docIndexOfRow(row);
        if (i < 0)
            continue;
        const BlockShape &shape = cachedShape(row);
        RowState &st = stateFor(m_rows.at(row));
        if (shape.view == BlockView::Table && updateTable(st, i))
            tableRows.append(row);
        else if (shape.view == BlockView::Chart && updateChart(st, i, shape.editText))
            chartRows.append(row);
    }
    if (!m_rows.isEmpty())
        Q_EMIT dataChanged(index(0), index(int(m_rows.size()) - 1),
                           {HtmlRole, RenderedTextRole, EmbedsRole, OnlyEmbedsRole, TransclusionsRole, PropertiesRole,
                            MarginTicksRole});
    emitRowsChanged(tableRows, {TableDataRole});
    emitRowsChanged(chartRows, {ChartDataRole});
}

void BlockListModel::followIndex()
{
    const VaultIndex *index = m_host ? m_host->taskIndex() : nullptr;
    // Without an index (or another one, another configuration) nothing tells what changed.
    if (!index || index->serial() != m_indexSerial || (m_config && m_host->vaultConfig() != m_configSource)) {
        invalidateRendering();
        return;
    }
    if (index->version() == m_indexVersion)
        return;
    const IndexChanges changes = index->changesSince(m_indexVersion);
    if (!changes.complete || changes.names) {
        invalidateRendering();
        return;
    }
    m_indexVersion = index->version();
    if (changes.notes.isEmpty())
        return;
    // (This page's own text is followed by refresh(): its rows render again as it is edited.)
    const QSet<QString> notes(changes.notes.cbegin(), changes.notes.cend());
    ReadContexts contexts;
    QList<int> htmlRows;
    QList<int> embedRows;
    QList<int> transclusionRows;
    QList<int> propertyRows;
    QList<int> tableRows;
    QList<int> chartRows;
    const auto foundBlocksChanged = [this](const QHash<QString, QString> &blocks) {
        for (auto it = blocks.cbegin(); it != blocks.cend(); ++it) {
            if ((m_host ? m_host->blockText(it.key()) : QString()) != it.value())
                return true;
        }
        return false;
    };
    const auto showsChanged = [&notes](const QVariant &embed) {
        return notes.contains(embed.toMap().value(u"path"_s).toString());
    };
    for (int row = 0; row < m_rows.size(); ++row) {
        const int i = docIndexOfRow(row);
        const quint64 uid = m_rows.at(row);
        if (i < 0 || !m_state.contains(uid))
            continue; // never asked for: rendered when it is, from the index as it is then
        // (Nothing below adds states: the reference stays valid.)
        RowState &st = stateFor(uid);
        if (st.htmlValid && readsChanged(st.htmlReads, notes, contexts)) {
            const QString before = st.html;
            st.htmlValid = false;
            if (renderHtml(i) != before)
                htmlRows.append(row);
        }
        // A drawing of a note (`![[Plan]]`, an Obsidian Excalidraw plugin file) changed — or a
        // transcluded note became one (its transclusion goes, a drawing embed comes instead).
        if (st.embedsValid
            && (std::ranges::any_of(std::as_const(st.embeds), showsChanged)
                || (st.transclusionsValid && st.transclusionSources.intersects(notes)))) {
            const QVariantList before = st.embeds;
            const bool onlyBefore = st.onlyEmbeds;
            st.embedsValid = false;
            ensureEmbeds(row);
            if (st.embeds != before || st.onlyEmbeds != onlyBefore)
                embedRows.append(row);
        }
        if (st.transclusionsValid
            && (st.transclusionSources.intersects(notes) || readsChanged(st.transclusionReads, notes, contexts)
                || foundBlocksChanged(st.transclusionBlocks))) {
            const QVariantList before = st.transclusions;
            st.transclusionsValid = false;
            ensureTransclusions(row);
            if (st.transclusions != before)
                transclusionRows.append(row);
        }
        if (st.propertiesValid && readsChanged(st.propertyReads, notes, contexts)) {
            const QVariantList before = st.properties;
            st.propertiesValid = false;
            ensureProperties(row);
            if (st.properties != before)
                propertyRows.append(row);
        }
        if (!st.tableReads.isEmpty() && readsChanged(st.tableReads, notes, contexts)) {
            st.cellHtml.clear();
            st.tableReads.clear();
            if (cachedShape(row).view == BlockView::Table && updateTable(st, i))
                tableRows.append(row);
        }
        // A chart of a query: its results may be others (a table's or a calc block's follows the
        // page, refresh()).
        if (st.chartValid && st.chartData.value(u"query"_s).toBool()) {
            const BlockShape &shape = cachedShape(row);
            if (shape.view == BlockView::Chart && updateChart(st, i, shape.editText))
                chartRows.append(row);
        }
    }
    emitRowsChanged(htmlRows, {HtmlRole, RenderedTextRole});
    emitRowsChanged(embedRows, {EmbedsRole, OnlyEmbedsRole});
    emitRowsChanged(transclusionRows, {TransclusionsRole});
    emitRowsChanged(propertyRows, {PropertiesRole});
    emitRowsChanged(tableRows, {TableDataRole});
    emitRowsChanged(chartRows, {ChartDataRole});
}

BlockTagStyle BlockListModel::tagStyleOf(const markdown::BlockEntry &e) const
{
    if (!m_host)
        return {};
    return markdown::tagStyleOf(e.kind, e.body, m_host->tagStyles()).value_or(BlockTagStyle{});
}

void BlockListModel::followTagStyles()
{
    if (!m_rows.isEmpty())
        Q_EMIT dataChanged(index(0), index(int(m_rows.size()) - 1), {TagTintRole, TagTintModeRole});
}

void BlockListModel::followMacros()
{
    ReadContexts contexts;
    QList<int> htmlRows;
    QList<int> transclusionRows;
    const auto showsMacro = [](const RenderReads &reads) {
        return std::ranges::any_of(reads, [](const RenderRead &r) { return r.kind == RenderRead::Macro; });
    };
    for (int row = 0; row < m_rows.size(); ++row) {
        const int i = docIndexOfRow(row);
        const quint64 uid = m_rows.at(row);
        if (i < 0 || !m_state.contains(uid))
            continue;
        RowState &st = stateFor(uid);
        if (st.htmlValid && showsMacro(st.htmlReads) && readsChanged(st.htmlReads, {}, contexts, true)) {
            const QString before = st.html;
            st.htmlValid = false;
            if (renderHtml(i) != before)
                htmlRows.append(row);
        }
        if (st.transclusionsValid && showsMacro(st.transclusionReads)
            && readsChanged(st.transclusionReads, {}, contexts, true)) {
            const QVariantList before = st.transclusions;
            st.transclusionsValid = false;
            ensureTransclusions(row);
            if (st.transclusions != before)
                transclusionRows.append(row);
        }
    }
    emitRowsChanged(htmlRows, {HtmlRole, RenderedTextRole});
    emitRowsChanged(transclusionRows, {TransclusionsRole});
}

} // namespace brulion::editor
