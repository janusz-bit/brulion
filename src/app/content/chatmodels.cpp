#include "chatmodels.h"
#include "calc/table.h"
#include "chart/chart.h"
#include "diagram/diagram.h"
#include "markdown/math.h"

#include "chat/chat.h"
#include "chatlineage.h"
#include "contentutil.h"
#include "dates/dates.h"
#include "markdown/blockdocument.h"
#include "markdown/inlinerenderer.h"
#include "text/text.h"
#include "util/paths.h"
#include "vault/vault.h"
#include "workspace.h"
#include "workspacechats.h"

#include <QColor>
#include <QDir>
#include <QFileInfo>
#include <QRegularExpression>

#include <algorithm>
#include <cmath>
#include <optional>
#include <utility>

using namespace Qt::StringLiterals;

namespace brulion::content {

namespace {

constexpr int kIndent = 16; // pixels per level of a list

} // namespace

// ---- ChatMessageModel ------------------------------------------------------------------------------

ChatMessageModel::ChatMessageModel(QObject *parent)
    : WorkspaceListModel(parent)
{
    setRefreshDelay(60);
    // A conversation another computer's app runs: its page as that computer has it, while this
    // device's copy lags behind the notebook's sync (WorkspaceChats::computerPage()).
    connect(this, &WorkspaceListModel::workspaceChanged, this, [this] {
        disconnect(m_computerPage);
        if (shell::Workspace *ws = workspace())
            m_computerPage = connect(ws->chats(), &shell::WorkspaceChats::computerPageChanged, this,
                                     [this](const QString &path) {
                                         if (path.compare(m_path, Qt::CaseInsensitive) == 0)
                                             scheduleRefresh();
                                     });
    });
}

void ChatMessageModel::setPath(const QString &path)
{
    if (m_path == path)
        return;
    m_path = path;
    m_revealed.clear();
    Q_EMIT pathChanged();
    scheduleRefresh();
}

void ChatMessageModel::setPalette(const QVariantMap &palette)
{
    if (m_palette == palette)
        return;
    m_palette = palette;
    Q_EMIT paletteChanged();
    scheduleRefresh();
}

void ChatMessageModel::setLocale(const QString &locale)
{
    if (m_locale == locale)
        return;
    m_locale = locale;
    Q_EMIT localeChanged();
    scheduleRefresh();
}

void ChatMessageModel::setBudget(int budget)
{
    if (m_budget == budget)
        return;
    m_budget = budget;
    Q_EMIT budgetChanged();
    scheduleRefresh();
}

namespace {

/// A table block of a message as a rich-text table: the header row bold, each cell's text
/// rendered (escaped) as a paragraph's, the columns aligned as the delimiter row says, the header
/// row on `tint` (the code's background), no box and no rules. Empty when `body` is no table (it is shown as written then).
/// QTextDocument lays the columns out in the bubble's width, wrapping a long cell.
/// A table's rules: the muted ink at a quarter (a quiet line on any ground).
QString tableRule(const QString &muted)
{
    QColor c = QColor::fromString(muted);
    if (!c.isValid())
        c = QColor(0x80, 0x80, 0x80);
    c.setAlphaF(0.28f);
    return c.name(QColor::HexArgb);
}

QString renderTable(const QString &body, const markdown::InlineRenderer &renderer, const QString &rule, int below,
                    int indent, int top, bool wide)
{
    // (In a list item the rows after the first are indented.)
    QStringList lines = body.split(u'\n');
    for (QString &line : lines)
        line = line.trimmed();
    const std::optional<calc::TableModel> table = calc::parseTable(lines.join(u'\n'));
    if (!table || table->header.isEmpty())
        return QString();
    const qsizetype columns = table->header.size();
    const auto cell = [&](bool header, const QString &text, int column) {
        const calc::TableAlign align = column < table->aligns.size() ? table->aligns.at(column) : calc::TableAlign::None;
        const QString alignment = align == calc::TableAlign::Right    ? u"right"_s
                                  : align == calc::TableAlign::Center ? u"center"_s
                                                                      : u"left"_s;
        const QString html = renderer.renderBlock(text, BlockKind::Paragraph);
        // (Room inside the cell: the first column flush with the text, the others apart. Wide: taller
        // rows. No band under the header: QTextDocument paints a cell's colour inside its padding
        // only — a broken strip.)
        const int edge = 0;
        const int high = wide ? 11 : 7;
        const QString padding = u"padding-top:%3px; padding-bottom:%3px; padding-left:%1px; padding-right:%2px;"_s
                                        .arg(column == 0 ? edge : 14)
                                        .arg(column == columns - 1 ? edge : 14)
                                        .arg(high);
        return header ? u"<th align=\"%1\" style=\"%3\"><b>%2</b></th>"_s.arg(alignment, html, padding)
                      : u"<td align=\"%1\" style=\"%3\">%2</td>"_s.arg(alignment, html, padding);
    };
    // A rule under the header and between the rows (as T3 Code's tables): QTextDocument draws no
    // cell's own border, so a rule is a row of one cell 1 px high on the rule's colour.
    const QString ruleRow = u"<tr><td colspan=\"%1\" bgcolor=\"%2\" style=\"padding:0px; font-size:1px;\"></td></tr>"_s
                                    .arg(columns)
                                    .arg(rule);
    // (Wide: across the message, its columns spread — the room between them the reader's.)
    QString out = u"<table border=\"0\" cellspacing=\"0\" cellpadding=\"0\"%4 style=\"border-collapse:collapse; "
                  "margin-top:%3px; margin-bottom:%1px; margin-left:%2px;\"><tr>"_s.arg(below)
                          .arg(indent)
                          .arg(top)
                          .arg(wide ? u" width=\"100%\""_s : QString());
    for (int c = 0; c < columns; ++c)
        out += cell(true, table->header.at(c), c);
    out += u"</tr>"_s;
    for (const QStringList &row : table->rows) {
        out += ruleRow + u"<tr>"_s;
        for (int c = 0; c < columns; ++c)
            out += cell(false, c < row.size() ? row.at(c) : QString(), c);
        out += u"</tr>"_s;
    }
    return out + u"</table>"_s;
}

} // namespace

namespace {

/// The parts of a message rendered: its blocks as rich text (`html`, the bubble's text) and, when
/// it has a drawing — a chart, a diagram, a display formula —, the segments shown one under
/// another (`segments`, else empty).
struct Rendered {
    QString html;
    QVariantList segments;
};

/// The rich text of `parts` as one: no space under the last paragraph (the bubble's padding, or
/// the gap between segments, is the room). "" for none.
QString joinParts(QStringList parts)
{
    if (parts.isEmpty())
        return QString();
    static const QRegularExpression room(u"margin-bottom:\\d+px;"_s);
    parts.last().replace(room, u"margin-bottom:0px;"_s);
    return parts.join(QString());
}

/// A fenced block's text between its fences — only when it is closed: an answer cut off mid-way
/// leaves its drawing open, and it is shown as written.
std::optional<QString> closedFence(const QString &body)
{
    QStringList lines = body.split(u'\n');
    if (lines.size() < 2)
        return std::nullopt;
    const QString open = lines.first().trimmed();
    const QString close = lines.last().trimmed();
    if (open.isEmpty() || (open.at(0) != u'`' && open.at(0) != u'~'))
        return std::nullopt;
    const QChar marker = open.at(0);
    qsizetype length = 0;
    while (length < open.size() && open.at(length) == marker)
        ++length;
    if (close.size() < length || std::ranges::any_of(close, [marker](QChar c) { return c != marker; }))
        return std::nullopt;
    lines.removeFirst();
    lines.removeLast();
    return lines.join(u'\n');
}

/// The LaTeX of a paragraph that is one display formula (`$$…$$` and nothing else), nullopt
/// otherwise.
std::optional<QString> displayFormula(const QString &body)
{
    const QString text = body.trimmed();
    if (!text.startsWith(u"$$"_s) || !text.endsWith(u"$$"_s))
        return std::nullopt;
    const QList<markdown::MathSpan> spans = markdown::findMathSpans(text);
    if (spans.size() != 1 || !spans.first().display || spans.first().from != 0 || spans.first().to != text.size())
        return std::nullopt;
    const markdown::MathSpan &span = spans.first();
    return text.sliced(span.contentFrom, span.contentTo - span.contentFrom).trimmed();
}

/// The numbers of a ```chart block of a message (BlockListModel's chartData: ok, labels, labelsName,
/// series), read from the message's own tables and calc blocks; nullopt when it cannot be drawn
/// (a mistake, no such table, a query — a message runs none): it is shown as written then.
std::optional<QVariantMap> messageChart(const QString &markdown, int line, const QString &source,
                                        calc::CalcLocale locale)
{
    const chart::SpecResult spec = chart::parseSpec(source);
    if (spec.error || spec.spec.source == chart::SourceKind::Query)
        return std::nullopt;
    const chart::DataResult data = chart::resolveData(spec.spec, chart::pageSources(markdown, line, locale));
    if (data.error)
        return std::nullopt;
    QVariantList series;
    for (const chart::Series &serie : data.data.series) {
        QVariantList values;
        values.reserve(serie.values.size());
        for (const double v : serie.values)
            values.append(std::isfinite(v) ? QVariant(v) : QVariant()); // a gap: null
        series.append(QVariantMap{{u"name"_s, serie.name}, {u"values"_s, values}});
    }
    return QVariantMap{{u"ok"_s, true},
                       {u"labels"_s, data.data.labels},
                       {u"labelsName"_s, data.data.labelsName},
                       {u"series"_s, series}};
}

/// A segment of a message: every key every kind has (the delegates read them all).
QVariantMap segment(const QString &kind, const QString &html, const QString &code = QString(),
                    const QString &source = QString(), const QVariantMap &chartData = QVariantMap(),
                    const QString &lang = QString())
{
    return QVariantMap{{u"kind"_s, kind}, {u"html"_s, html}, {u"code"_s, code}, {u"source"_s, source},
                       {u"chartData"_s, chartData}, {u"lang"_s, lang}};
}

/// `html` with each code span that names a file of `folder` (a thread's: docs/CODE-FILES.md) as a
/// link to it — `pantry/units.py`, `src/main.cpp:12` —, opened in Code mode's viewer
/// (ChatView.followLink); "" `folder`: as it is.
QString linkFilePaths(const QString &html, const QString &folder, const QString &color)
{
    if (folder.isEmpty() || !html.contains(u"<code"_s))
        return html;
    static const QRegularExpression span(u"<code style=\"[^\"]*\">([A-Za-z0-9_./@+~-]+?)(:\\d+)?</code>"_s);
    static const QRegularExpression shaped(u"^(?:[A-Za-z0-9_@+~.-]+/)*[A-Za-z0-9_@+~-][A-Za-z0-9_@+~.-]*$"_s);
    const QDir root(folder);
    QString out;
    qsizetype from = 0;
    for (auto it = span.globalMatch(html); it.hasNext();) {
        const QRegularExpressionMatch m = it.next();
        const QString path = m.captured(1);
        // (A path: with a folder or an extension, inside the folder, there.)
        const bool named = (path.contains(u'/') || path.lastIndexOf(u'.') > 0) && !path.startsWith(u"../"_s)
                           && !path.contains(u"/../"_s) && shaped.match(path).hasMatch();
        if (!named || !QFileInfo::exists(root.filePath(path)))
            continue;
        out += QStringView(html).sliced(from, m.capturedStart() - from);
        // (The link's colour on the code's text, no underline: as the renderer's links.)
        QString code = m.captured(0);
        code.insert(code.indexOf(u"\">"_s), u"; color:"_s + color);
        out += u"<a href=\""_s + QString(path + m.captured(2)).toHtmlEscaped() + u"\" style=\"color:"_s + color
               + u";text-decoration:none\">"_s + code + u"</a>"_s;
        from = m.capturedEnd();
    }
    if (from == 0)
        return html;
    out += QStringView(html).sliced(from);
    return out;
}

Rendered renderParts(const QString &markdown, const markdown::RenderContext &context, const QString &filesFolder = QString(),
                     bool wideTables = false)
{
    const markdown::BlockDocument doc(markdown);
    const markdown::InlineRenderer renderer(context);
    const calc::CalcLocale calcLocale =
            context.locale == dates::UiLocale::English ? calc::CalcLocale::English : calc::CalcLocale::Polish;
    static const QRegularExpression ordered(u"^\\s*(\\d{1,9}[.)])"_s);
    QStringList parts;   // every block's rich text (the whole message's)
    QStringList run;     // the blocks since the last drawing (a text segment)
    QVariantList segments;
    bool drawn = false;  // a segment that is a drawing
    const auto endRun = [&] {
        if (!run.isEmpty())
            segments.append(segment(u"text"_s, joinParts(std::exchange(run, {}))));
    };
    for (int i = 0; i < doc.count(); ++i) {
        const markdown::BlockEntry &b = doc.at(i);
        const int indent = b.depth * kIndent;
        // Room under a block: more after a blank line (a paragraph's end), little between the
        // items of a list.
        const int below = b.trailing.contains(u'\n') ? 10 : b.kind == BlockKind::ListItem ? 2 : 6;
        QString part;
        if (b.kind == BlockKind::Table)
            part = renderTable(b.body, renderer, tableRule(context.palette.muted), below, indent,
                               parts.isEmpty() ? 0 : 6, wideTables);
        if (!part.isEmpty()) {
            // (A table.)
        } else if (b.kind == BlockKind::Code || b.kind == BlockKind::Table || b.kind == BlockKind::Html
                   || b.kind == BlockKind::Frontmatter) {
            part = u"<pre style=\"margin-top:0px; margin-bottom:%1px; margin-left:%2px;\">%3</pre>"_s.arg(below)
                           .arg(indent)
                           .arg((b.kind == BlockKind::Code ? markdown::fencedCode(b.body) : b.body).toHtmlEscaped());
        } else if (b.kind == BlockKind::Rule) {
            part = u"<hr/>"_s;
        } else {
            QString html = linkFilePaths(renderer.renderBlock(b.body, b.kind), filesFolder, context.palette.link.toHtmlEscaped());
            int top = 0;
            int hanging = 0; // a list item's marker hangs left of its text (its lines wrap under the text)
            if (b.kind == BlockKind::Heading) {
                // A title of the answer: a step larger for # and ##, more room above it than under.
                qsizetype level = 0;
                while (level < b.body.size() && b.body.at(level) == u'#')
                    ++level;
                html = level >= 1 && level <= 2 ? u"<span style=\"font-size:large;\"><b>"_s + html + u"</b></span>"_s
                                                : u"<b>"_s + html + u"</b>"_s;
                top = parts.isEmpty() ? 0 : 6;
            }
            if (b.kind == BlockKind::ListItem && !b.taskStatus) {
                const auto number = ordered.match(b.prefix);
                html = (number.hasMatch() ? number.captured(1) + u"&nbsp;"_s : u"•&nbsp;&nbsp;"_s) + html;
                hanging = number.hasMatch() ? 18 : 12;
            }
            if (!html.isEmpty())
                part = u"<p style=\"margin-top:%4px; margin-bottom:%1px; margin-left:%2px; text-indent:%5px;\">%3</p>"_s.arg(below)
                               .arg(indent + hanging)
                               .arg(html)
                               .arg(top)
                               .arg(-hanging);
        }
        if (part.isEmpty())
            continue;
        parts.append(part);
        // A drawing (docs/UI.md "AI chat"): a closed ```chart block whose numbers are in the message,
        // a closed ```mermaid block of a type Brulion draws, a ```math block or a paragraph that is
        // one $$…$$ formula. Its segment keeps the block's rich text as written: the view shows it
        // when the diagram cannot be drawn after all.
        QVariantMap visual;
        if (b.kind == BlockKind::Code) {
            const QString lang = b.lang.toLower();
            if (const std::optional<QString> inner = closedFence(b.body); inner && !inner->trimmed().isEmpty()) {
                if (lang == u"chart") {
                    if (const std::optional<QVariantMap> data = messageChart(markdown, b.line, *inner, calcLocale))
                        visual = segment(u"chart"_s, joinParts({part}), *inner, b.body, *data);
                } else if (lang == u"mermaid") {
                    const diagram::Kind kind = diagram::detectKind(*inner);
                    if (kind != diagram::Kind::Unsupported && kind != diagram::Kind::Unknown)
                        visual = segment(u"diagram"_s, joinParts({part}), *inner, b.body);
                } else if (lang == u"math" || lang == u"latex" || lang == u"tex") {
                    if (const QString formula = markdown::renderMath(*inner, true); !formula.isEmpty())
                        visual = segment(u"math"_s, formula, *inner, b.body);
                }
                // Any other closed block of code (and a drawing that cannot be drawn): a code
                // block with its language and Copy (ChatSegment), not a run of preformatted text.
                if (visual.isEmpty())
                    visual = segment(u"code"_s, joinParts({part}), *inner, b.body, {}, b.lang);
            }
        } else if (b.kind == BlockKind::Paragraph) {
            if (const std::optional<QString> latex = displayFormula(b.body)) {
                if (const QString formula = markdown::renderMath(*latex, true); !formula.isEmpty())
                    visual = segment(u"math"_s, formula, *latex, b.body);
            }
        }
        if (visual.isEmpty()) {
            run.append(part);
            continue;
        }
        endRun();
        segments.append(visual);
        drawn = true;
    }
    endRun();
    Rendered out;
    out.html = parts.isEmpty() ? u"…"_s : joinParts(parts);
    if (drawn)
        out.segments = segments;
    return out;
}

} // namespace

QString ChatMessageModel::renderMessage(const QString &markdown, const markdown::RenderContext &context,
                                       const QString &filesFolder, bool wideTables)
{
    return renderParts(markdown, context, filesFolder, wideTables).html;
}

QVariantList ChatMessageModel::renderSegments(const QString &markdown, const markdown::RenderContext &context,
                                              const QString &filesFolder, bool wideTables)
{
    return renderParts(markdown, context, filesFolder, wideTables).segments;
}

ChatMessageModel::LiveTail ChatMessageModel::splitLiveTail(const QString &tail)
{
    LiveTail out;
    // A fence: up to three spaces, then ``` or ~~~ (WorkspaceChats::splitWritten's), closed only
    // by its own kind, at least as long, with nothing after it.
    const auto fenceAt = [](QStringView line, qsizetype *indent, qsizetype *run) {
        *indent = 0;
        while (*indent < line.size() && *indent < 4 && line.at(*indent) == u' ')
            ++*indent;
        const QStringView rest = line.sliced(*indent);
        *run = 0;
        while (*run < rest.size() && (rest.at(*run) == u'`' || rest.at(*run) == u'~') && rest.at(*run) == rest.at(0))
            ++*run;
        return *indent < 4 && *run >= 3;
    };
    qsizetype start = -1;
    qsizetype indent = 0;
    qsizetype run = 0;
    QChar marker;
    QStringList lines;
    for (qsizetype at = 0; at < tail.size();) {
        qsizetype end = tail.indexOf(u'\n', at);
        if (end < 0)
            end = tail.size();
        const QStringView line = QStringView(tail).sliced(at, end - at);
        if (start < 0) {
            if (fenceAt(line, &indent, &run)) {
                const QStringView info = line.sliced(indent + run).trimmed();
                marker = line.at(indent);
                // (A ``` fence's info string has no backtick: "```a```" is inline code.)
                if (marker == u'~' || !info.contains(u'`')) {
                    start = at;
                    out.found = true;
                    qsizetype word = 0;
                    while (word < info.size() && !info.at(word).isSpace())
                        ++word;
                    out.lang = info.first(word).toString();
                    out.before = tail.left(at);
                }
            }
        } else {
            qsizetype i = 0;
            qsizetype r = 0;
            if (fenceAt(line, &i, &r) && line.at(i) == marker && r >= run && line.sliced(i + r).trimmed().isEmpty()) {
                out.closed = true;
                out.source = tail.mid(start, end - start);
                out.after = tail.mid(std::min(end + 1, tail.size()));
                break;
            }
            // (The last line, still being written, that may become the closing fence is held
            // back: the code shown only ever grows.)
            if (end == tail.size() && r > 0 && r == line.size() - i && line.at(i) == marker)
                break;
            // (The fence's indentation off each line, as far as the line has it.)
            qsizetype strip = 0;
            while (strip < indent && strip < line.size() && line.at(strip) == u' ')
                ++strip;
            lines.append(line.sliced(strip).toString());
        }
        at = end + 1;
    }
    if (!out.found) {
        out.before = tail;
        return out;
    }
    out.code = lines.join(u'\n');
    if (!out.closed)
        out.source = tail.mid(start);
    // (The newline before the fence belongs to neither part.)
    while (!out.before.isEmpty() && out.before.back().isSpace())
        out.before.chop(1);
    return out;
}

namespace {

/// `line` is only block markers — quotes, list bullets or numbers, a task's box (whole or begun)
/// — or a heading's hashes with nothing after them: drawn, it is an empty shape.
bool bareMarkers(QStringView line)
{
    qsizetype i = 0;
    const auto spaces = [&] {
        while (i < line.size() && (line.at(i) == u' ' || line.at(i) == u'\t'))
            ++i;
    };
    const auto endsHere = [&](qsizetype at) {
        return at >= line.size() || line.at(at) == u' ' || line.at(at) == u'\t';
    };
    spaces();
    if (i < line.size() && line.at(i) == u'#') {
        qsizetype run = 0;
        while (i + run < line.size() && line.at(i + run) == u'#')
            ++run;
        return run <= 6 && line.sliced(i + run).trimmed().isEmpty();
    }
    bool any = false;
    while (i < line.size()) {
        const QChar c = line.at(i);
        if (c == u'>') {
            ++i;
        } else if ((c == u'-' || c == u'*' || c == u'+') && endsHere(i + 1)) {
            ++i;
        } else if (c.isDigit()) {
            qsizetype d = i;
            while (d < line.size() && d - i < 9 && line.at(d).isDigit())
                ++d;
            if (d >= line.size() || (line.at(d) != u'.' && line.at(d) != u')') || !endsHere(d + 1))
                return false;
            i = d + 1;
        } else if (c == u'[' && any) {
            // A task's box, whole or begun: "[", "[ ", "[x", "[ ]".
            qsizetype b = i + 1;
            if (b < line.size() && (line.at(b) == u' ' || line.at(b) == u'x' || line.at(b) == u'X'))
                ++b;
            if (b < line.size() && line.at(b) == u']')
                ++b;
            if (!endsHere(b))
                return false;
            i = b;
        } else {
            return false;
        }
        any = true;
        spaces();
    }
    return any;
}

/// `line` (a table's row) is its delimiter row: pipes, dashes, colons and spaces, a dash in it.
bool delimiterRow(QStringView line)
{
    bool dash = false;
    for (const QChar c : line) {
        if (c == u'-')
            dash = true;
        else if (c != u'|' && c != u':' && c != u' ' && c != u'\t')
            return false;
    }
    return dash;
}

/// A line of a table: up to three spaces, then a pipe.
bool tableLine(QStringView line)
{
    qsizetype i = 0;
    while (i < line.size() && i < 4 && line.at(i) == u' ')
        ++i;
    return i < 4 && i < line.size() && line.at(i) == u'|';
}

/// shownTail()'s rules for text outside a code block.
QString holdBackLines(const QString &text)
{
    const bool ended = text.endsWith(u'\n');
    const QString body = ended ? text.chopped(1) : text;
    const qsizetype lastStart = body.lastIndexOf(u'\n') + 1;
    const auto cutAt = [&](qsizetype at) {
        QString kept = text.left(at);
        while (!kept.isEmpty() && kept.back().isSpace())
            kept.chop(1);
        return kept;
    };
    // The trailing run of table lines: whole once its first row ended (a header alone reads as a
    // table with nothing in it), its last row once that row has ended.
    QList<qsizetype> starts{0}; // each line's start in `body`
    for (qsizetype at = body.indexOf(u'\n'); at >= 0; at = body.indexOf(u'\n', at + 1))
        starts.append(at + 1);
    const auto lineAt = [&](qsizetype n) {
        const qsizetype end = n + 1 < starts.size() ? starts.at(n + 1) - 1 : body.size();
        return QStringView(body).sliced(starts.at(n), end - starts.at(n));
    };
    qsizetype first = starts.size(); // the run's first line
    while (first > 0 && tableLine(lineAt(first - 1)))
        --first;
    const qsizetype rows = starts.size() - first;
    if (rows > 0) {
        const bool formed = rows >= 3 && delimiterRow(lineAt(first + 1)) && (rows > 3 || ended);
        if (!formed)
            return cutAt(starts.at(first));
        if (!ended && rows > 2)
            return cutAt(lastStart);
        return text;
    }
    if (ended)
        return text;
    const QStringView last = QStringView(body).sliced(lastStart);
    // A fence's first backticks or tildes ("`", "``"): inline code's, or a block of code's.
    const QStringView trimmed = last.trimmed();
    const bool fenceBegun = !trimmed.isEmpty() && trimmed.size() <= 2 && (trimmed.count(u'`') == trimmed.size() || trimmed.count(u'~') == trimmed.size());
    if (bareMarkers(last) || fenceBegun)
        return cutAt(lastStart);
    return text;
}

} // namespace

QString ChatMessageModel::shownTail(const QString &tail)
{
    const LiveTail t = splitLiveTail(tail);
    QString shown;
    if (!t.found)
        shown = holdBackLines(tail);
    else if (!t.closed)
        // (A block of code opened with no line of code yet: drawn, an empty box.)
        shown = t.code.isEmpty() ? holdBackLines(tail.left(tail.size() - t.source.size())) : tail;
    else
        shown = tail.left(tail.size() - t.after.size()) + holdBackLines(t.after);
    // (Something held back: the blank before it too.)
    if (shown.size() < tail.size()) {
        while (!shown.isEmpty() && shown.back().isSpace())
            shown.chop(1);
    }
    return shown;
}

QVariantMap ChatMessageModel::liveTail(const QString &markdown) const
{
    const LiveTail t = splitLiveTail(shownTail(markdown));
    QVariantMap code;
    if (t.found)
        code = segment(u"code"_s, QString(), t.code, t.source, {}, t.lang);
    return QVariantMap{{u"before"_s, render(t.before)}, {u"after"_s, render(t.after)}, {u"code"_s, code}};
}

void ChatMessageModel::setFilesFolder(const QString &folder)
{
    if (m_filesFolder == folder)
        return;
    m_filesFolder = folder;
    Q_EMIT filesFolderChanged();
    scheduleRefresh();
}

void ChatMessageModel::setWideTables(bool wide)
{
    if (m_wideTables == wide)
        return;
    m_wideTables = wide;
    Q_EMIT wideTablesChanged();
    scheduleRefresh();
}

markdown::RenderContext ChatMessageModel::messageContext() const
{
    shell::Workspace *ws = workspace();
    if (!ws || !ws->isOpen())
        return {};
    return renderContext(vaultIndex(), m_path, effectiveToday(QString(), ws), dates::uiLocaleOr(m_locale),
                         paletteFromMap(m_palette));
}

QString ChatMessageModel::render(const QString &markdown) const
{
    shell::Workspace *ws = workspace();
    if (markdown.isEmpty() || !ws || !ws->isOpen())
        return QString();
    return renderMessage(markdown, messageContext(), m_filesFolder, m_wideTables);
}

QVariantList ChatMessageModel::segments(const QString &markdown) const
{
    shell::Workspace *ws = workspace();
    if (markdown.isEmpty() || !ws || !ws->isOpen())
        return {};
    return renderSegments(markdown, messageContext(), m_filesFolder, m_wideTables);
}

void ChatMessageModel::refresh()
{
    QList<Row> next;
    QString page, title;
    bool exists = false;
    int omitted = 0;
    shell::Workspace *ws = workspace();
    const QString theirs = ws && ws->isOpen() && !m_path.isEmpty() ? ws->chats()->computerPage(m_path) : QString();
    if (ws && ws->isOpen() && !m_path.isEmpty() && (ws->exists(m_path) || !theirs.isEmpty())) {
        bool ok = !theirs.isEmpty();
        const QString content = ok ? theirs : ws->read(m_path, &ok);
        const chat::Conversation conversation = ok ? chat::parse(content) : chat::Conversation();
        exists = !conversation.messages.isEmpty();
        page = conversation.page;
        title = ChatListModel::splitTitle(paths::pageTitle(m_path)).second;
        const QDate today = effectiveToday(QString(), ws);
        const markdown::RenderContext context = messageContext();
        omitted = chat::firstSent(conversation, m_budget);
        // (A side chat's pane: not the copy of its conversation.)
        const qsizetype first = m_ownOnly && !conversation.side.isEmpty()
                                        ? std::min<qsizetype>(conversation.sideFrom, conversation.messages.size())
                                        : 0;
        QDate lastDay;
        for (qsizetype i = first; i < conversation.messages.size(); ++i) {
            const chat::Message &m = conversation.messages.at(i);
            Row r;
            r.role = m.role == chat::Role::User ? u"user"_s : u"assistant"_s;
            r.text = m.text;
            // (The pictures are shown apart: the bubble's text is the rest.)
            const QString words = m.pictures.isEmpty() ? m.text : chat::withoutPictures(m.text);
            if (!words.trimmed().isEmpty() || m.pictures.isEmpty()) {
                Rendered rendered = renderParts(words, context, m_filesFolder, m_wideTables);
                r.html = std::move(rendered.html);
                r.segments = std::move(rendered.segments);
            }
            r.line = m.line;
            if (m.time.isValid()) {
                r.time = m.time.toString(u"HH:mm"_s);
                if (m.time.date() != lastDay) {
                    r.day = dates::formatHuman(DateSpec{m.time.date(), QTime()}, dates::uiLocaleOr(m_locale), today);
                    if (!r.day.isEmpty())
                        r.day[0] = r.day.at(0).toUpper(); // ("Dziś", "Wczoraj": a heading of its own)
                }
                lastDay = m.time.date();
            }
            for (const QString &picture : m.pictures) {
                const QUrl url = ws->chats()->pictureUrl(picture, m_path);
                if (!url.isValid())
                    continue;
                r.pictures.append(url);
                const QString resolved = ws->chats()->picturePath(picture, m_path);
                r.picturePaths.append(resolved.isEmpty() ? picture : resolved);
            }
            r.sent = i >= omitted;
            r.firstSent = omitted > 0 && i == omitted;
            r.number = int(i + 1);
            r.flag = m.flag == chat::Flag::Reported ? u"reported"_s : m.flag == chat::Flag::Hidden ? u"hidden"_s : QString();
            if (!m.from.isEmpty()) {
                const QString from = shell::ChatLineage::resolveParent(ws, m.from, m_path);
                r.wakeFrom = from.isEmpty() ? m.from : from;
                r.wakeName = ws->chats()->nameOf(r.wakeFrom);
            }
            next.append(r);
        }
    }
    // A message opened again whose mark went: folded again when it is marked once more.
    for (auto it = m_revealed.begin(); it != m_revealed.end();) {
        const int number = *it;
        const auto row = std::ranges::find_if(next, [number](const Row &r) { return r.number == number; });
        if (row == next.end() || row->flag.isEmpty())
            it = m_revealed.erase(it);
        else
            ++it;
    }
    // Rows by their number: a message keeps its place, a new one comes last (its delegate and the
    // list's position stay as they are) — also when the lines above move (a line of the
    // frontmatter: a partner chosen, an answer reported).
    applyRows(
            m_rows, next, [](const Row &r) { return r.number; },
            [](const Row &a, const Row &b) {
                return a.role == b.role && a.text == b.text && a.html == b.html && a.segments == b.segments
                       && a.line == b.line && a.time == b.time && a.day == b.day && a.pictures == b.pictures
                       && a.sent == b.sent && a.firstSent == b.firstSent && a.flag == b.flag && a.wakeFrom == b.wakeFrom
                       && a.wakeName == b.wakeName;
            });
    m_page = page;
    m_title = title;
    m_exists = exists;
    m_omitted = omitted;
    Q_EMIT loaded();
}

QVariant ChatMessageModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() < 0 || index.row() >= m_rows.size())
        return {};
    const Row &r = m_rows.at(index.row());
    switch (role) {
    case RoleRole: return r.role;
    case HtmlRole: return r.html;
    case TextRole: return r.text;
    case LineRole: return r.line;
    case TimeRole: return r.time;
    case DayRole: return r.day;
    case PicturesRole: return QVariant::fromValue(r.pictures);
    case PicturePathsRole: return r.picturePaths;
    case SegmentsRole: return r.segments;
    case SentRole: return r.sent;
    case FirstSentRole: return r.firstSent;
    case FlagRole: return r.flag;
    case RevealedRole: return !r.flag.isEmpty() && m_revealed.contains(r.number);
    case WakeFromRole: return r.wakeFrom;
    case WakeNameRole: return r.wakeName;
    case NumberRole: return r.number;
    default: return {};
    }
}

QHash<int, QByteArray> ChatMessageModel::roleNames() const
{
    return {{RoleRole, "sender"},         {HtmlRole, "messageHtml"},
            {TextRole, "markdown"},       {LineRole, "line"},
            {TimeRole, "time"},           {DayRole, "day"},
            {PicturesRole, "pictures"},   {SentRole, "sent"},
            {FirstSentRole, "firstSent"}, {PicturePathsRole, "picturePaths"},
            {FlagRole, "flag"},           {RevealedRole, "revealed"},
            {SegmentsRole, "segments"},   {WakeFromRole, "wakeFrom"},
            {WakeNameRole, "wakeName"},   {NumberRole, "number"}};
}

void ChatMessageModel::setOwnOnly(bool own)
{
    if (m_ownOnly == own)
        return;
    m_ownOnly = own;
    Q_EMIT ownOnlyChanged();
    scheduleRefresh();
}

QString ChatMessageModel::textAt(int row) const
{
    return row >= 0 && row < m_rows.size() ? m_rows.at(row).text : QString();
}

QVariantList ChatMessageModel::segmentsAt(int row) const
{
    return row >= 0 && row < m_rows.size() ? m_rows.at(row).segments : QVariantList();
}

QString ChatMessageModel::questionBefore(int row) const
{
    if (row <= 0 || row >= m_rows.size())
        return {};
    int i = row - 1;
    while (i >= 0 && m_rows.at(i).role != u"user")
        --i; // (the answers of its turn before it)
    QStringList questions;
    for (; i >= 0 && m_rows.at(i).role == u"user"; --i) {
        const QString text = chat::withoutPictures(m_rows.at(i).text).trimmed();
        if (!text.isEmpty())
            questions.prepend(text);
    }
    return questions.join(u"\n\n"_s);
}

void ChatMessageModel::reveal(int row, bool shown)
{
    if (row < 0 || row >= m_rows.size())
        return;
    const int number = m_rows.at(row).number;
    if (shown == m_revealed.contains(number))
        return;
    if (shown)
        m_revealed.insert(number);
    else
        m_revealed.remove(number);
    Q_EMIT dataChanged(index(row), index(row), {RevealedRole});
}

int ChatMessageModel::lineOf(int row) const
{
    return row >= 0 && row < m_rows.size() ? m_rows.at(row).line : -1;
}

QList<int> ChatMessageModel::rowsMatching(const QString &query) const
{
    QList<int> out;
    const QStringList words = text::foldKey(query).split(u' ', Qt::SkipEmptyParts);
    if (words.isEmpty())
        return out;
    for (int i = 0; i < m_rows.size(); ++i) {
        const QString folded = text::foldKey(m_rows.at(i).text);
        if (std::ranges::all_of(words, [&folded](const QString &w) { return folded.contains(w); }))
            out << i;
    }
    return out;
}

int ChatMessageModel::rowOfLine(int line) const
{
    int found = -1;
    for (int i = 0; i < m_rows.size() && m_rows.at(i).line <= line; ++i)
        found = i;
    return line < 0 ? -1 : found;
}

// ---- ChatListModel ---------------------------------------------------------------------------------

ChatListModel::ChatListModel(QObject *parent)
    : WorkspaceListModel(parent)
{
    // The turns that run, wait, ask or failed and the unread answers: the rows say so, the ones
    // that need the user come first (no reading of the pages). Coalesced: a turn changes a lot.
    m_stateTimer.setSingleShot(true);
    m_stateTimer.setInterval(0);
    connect(&m_stateTimer, &QTimer::timeout, this, &ChatListModel::rebuild);
    m_wakeTimer.setSingleShot(true);
    connect(&m_wakeTimer, &QTimer::timeout, this, &ChatListModel::rebuild);
    connect(this, &WorkspaceListModel::workspaceChanged, this, [this] {
        for (const QMetaObject::Connection &c : std::as_const(m_turnsChanged))
            disconnect(c);
        m_turnsChanged.clear();
        if (shell::Workspace *ws = workspace()) {
            shell::WorkspaceChats *chats = ws->chats();
            m_turnsChanged = {
                    connect(chats, &shell::WorkspaceChats::stateChanged, this, &ChatListModel::turnsChanged),
                    connect(chats, &shell::WorkspaceChats::questionsChanged, this, &ChatListModel::turnsChanged),
                    connect(chats, &shell::WorkspaceChats::attentionChanged, this, &ChatListModel::turnsChanged),
            };
        }
    });
}

void ChatListModel::turnsChanged()
{
    if (!m_rows.isEmpty())
        Q_EMIT dataChanged(index(0), index(int(m_rows.size()) - 1), {RunningRole, QueuedRole});
    if (!m_stateTimer.isActive())
        m_stateTimer.start();
}

void ChatListModel::setLocale(const QString &locale)
{
    if (m_locale == locale)
        return;
    m_locale = locale;
    Q_EMIT localeChanged();
    scheduleRefresh();
}

void ChatListModel::setProject(const QString &project)
{
    if (m_project == project)
        return;
    m_project = project;
    Q_EMIT projectChanged();
    rebuild();
}

void ChatListModel::setQuery(const QString &query)
{
    if (m_query == query)
        return;
    m_query = query;
    Q_EMIT queryChanged();
    rebuild();
}

void ChatListModel::setFilter(const QString &filter)
{
    if (m_filter == filter)
        return;
    m_filter = filter;
    Q_EMIT filterChanged();
    rebuild();
}

void ChatListModel::setSortBy(const QString &sort)
{
    const QString clean = sort == u"created" ? sort : u"activity"_s;
    if (m_sortBy == clean)
        return;
    m_sortBy = clean;
    Q_EMIT sortByChanged();
    rebuild();
}

void ChatListModel::setShowArchived(bool show)
{
    if (m_showArchived == show)
        return;
    m_showArchived = show;
    Q_EMIT showArchivedChanged();
    rebuild();
}

std::pair<QString, QString> ChatListModel::splitTitle(const QString &title)
{
    return chat::splitTitle(title);
}

QString ChatListModel::matchExcerpt(const QString &line, const QStringList &terms)
{
    constexpr int Before = 24; // characters kept before the first match
    const QString words = chat::preview(line, 400);
    const QList<int> at = matchPositions(words, terms, false);
    if (at.isEmpty() || at.first() <= Before + 8)
        return words;
    // From a word a little before it.
    qsizetype from = at.first() - Before;
    const qsizetype space = words.indexOf(u' ', from);
    if (space >= 0 && space < at.first())
        from = space + 1;
    if (words.at(from).isLowSurrogate())
        ++from;
    return u"…"_s + words.mid(from);
}

void ChatListModel::refresh()
{
    QList<Entry> next;
    shell::Workspace *ws = workspace();
    if (ws && ws->isOpen() && ws->vault()) {
        const QList<FileStat> files = ws->vault()->markdownFiles();
        for (const FileStat &f : files) {
            if (!chat::inFolder(f.path))
                continue;
            bool ok = false;
            const QString content = ws->read(f.path, &ok);
            if (!ok)
                continue;
            const chat::Conversation conversation = chat::parse(content);
            if (conversation.messages.isEmpty())
                continue;
            // A side chat (/btw): shown inside its conversation only — unless that one is gone.
            if (!conversation.side.isEmpty()
                && !shell::ChatLineage::resolveParent(ws, conversation.side, f.path).isEmpty())
                continue;
            Entry e;
            e.path = f.path;
            const auto [date, title] = splitTitle(paths::pageTitle(f.path));
            e.date = date;
            e.title = title;
            e.foldedTitle = text::foldKey(title);
            e.modified = f.mtime;
            const chat::Message &last = conversation.messages.last();
            // (An answer the user reported or hid is not shown here either.)
            e.preview = last.flag == chat::Flag::Reported ? tr("Reported response")
                        : last.flag == chat::Flag::Hidden ? tr("Hidden response")
                                                          : chat::preview(last.text);
            e.fromAi = last.role == chat::Role::Assistant;
            e.messages = int(conversation.messages.size());
            e.pinned = conversation.pinned;
            e.archived = conversation.archived;
            e.project = conversation.project;
            e.worktree = conversation.worktree;
            e.branch = conversation.worktree.isEmpty() ? QString() : conversation.branch;
            if (!conversation.project.isEmpty())
                e.state = codethreads::readState(content);
            const QDateTime started = conversation.messages.first().time.isValid()
                                              ? conversation.messages.first().time
                                              : QDateTime(QDate::fromString(date, Qt::ISODate), QTime(0, 0));
            e.created = started.isValid() ? started.toMSecsSinceEpoch() : 0;
            e.texts.reserve(conversation.messages.size());
            for (const chat::Message &m : conversation.messages)
                e.texts.append({m.line, m.text, text::foldKey(m.text)});
            next.append(e);
        }
    }
    m_all = std::move(next);
    rebuild();
}

void ChatListModel::rebuild()
{
    m_stateTimer.stop();
    const shell::Workspace *ws = workspace();
    shell::WorkspaceChats *chats = ws ? ws->chats() : nullptr;
    const QStringList terms = searchTerms(m_query);
    const bool searching = !terms.isEmpty();
    // (Code mode's filter: the title and the branch, not the messages.)
    const QStringList filterTerms = searchTerms(m_filter);
    const auto hasAll = [&terms](const QString &folded) {
        return std::ranges::all_of(terms, [&folded](const QString &t) { return folded.contains(t); });
    };
    QList<Row> next;
    int archived = 0, pinned = 0, settled = 0, snoozed = 0;
    const QDateTime now = ws ? ws->now() : QDateTime::currentDateTime();
    for (const Entry &e : std::as_const(m_all)) {
        // The notebook's conversations, or Code mode's threads (of one project).
        if (m_project.isEmpty() ? !e.project.isEmpty()
            : m_project == u"*" ? e.project.isEmpty()
                                : e.project != m_project)
            continue;
        if (!filterTerms.isEmpty()) {
            const QString folded = e.foldedTitle + u' ' + text::foldKey(e.branch);
            if (!std::ranges::all_of(filterTerms, [&folded](const QString &t) { return folded.contains(t); }))
                continue;
        }
        Row r;
        if (searching) {
            if (hasAll(e.foldedTitle)) {
                r.titleMatches = matchPositions(e.title, terms, false);
            } else {
                // The newest message that has all of the words, at its line that has the most.
                const auto found = std::find_if(e.texts.crbegin(), e.texts.crend(),
                                                [&](const Entry::Text &t) { return hasAll(t.folded); });
                if (found == e.texts.crend())
                    continue;
                QString best;
                qsizetype most = -1;
                for (const QString &line : found->text.split(u'\n')) {
                    const QString folded = text::foldKey(line);
                    const qsizetype n =
                            std::ranges::count_if(terms, [&](const QString &t) { return folded.contains(t); });
                    if (n > most) {
                        most = n;
                        best = line;
                    }
                }
                r.matchText = matchExcerpt(best, terms);
                r.matchMatches = matchPositions(r.matchText, terms, false);
                r.matchLine = found->line;
            }
        }
        if (chats) {
            r.asking = chats->asking(e.path);
            r.failure = chats->failureOf(e.path).section(u'\n', 0, 0).trimmed();
        }
        placeRow(r, e, now);
        archived += r.section == u"archived";
        pinned += r.section == u"pinned";
        settled += r.section == u"settled";
        snoozed += r.section == u"snoozed";
        if (r.section == u"archived" && !m_showArchived && !searching)
            continue;
        if ((r.section == u"settled" || r.section == u"snoozed") && !m_showSettled && !searching)
            continue;
        r.path = e.path;
        r.title = e.title;
        r.date = e.date;
        r.modified = e.modified;
        r.preview = e.preview;
        r.fromAi = e.fromAi;
        r.messages = e.messages;
        r.pinned = e.pinned;
        r.archived = e.archived;
        r.project = e.project;
        r.worktree = e.worktree;
        r.branch = e.branch;
        r.created = e.created;
        if (chats) {
            r.question = r.asking ? chats->questionText(e.path).section(u'\n', 0, 0).trimmed() : QString();
            r.unread = chats->isUnread(e.path);
            // (Code mode's threads: an unread answer is marked, not moved, and a running turn is the
            // thread's activity now — the order holds while a turn runs. UX benchmark round 4: a thread
            // that finished meanwhile jumped above the running one, and back once it was read.)
            const bool thread = !m_project.isEmpty();
            r.cameBack = r.asking || !r.failure.isEmpty() || (r.unread && !thread)
                                 ? std::max<qint64>(chats->cameBack(e.path), 1)
                                 : 0;
            r.activeNow = thread && chats->isRunning(e.path);
        }
        next.append(r);
    }
    const auto rank = [](const Row &r) {
        static const QStringList order{u"pinned"_s, u"recent"_s, u"snoozed"_s, u"settled"_s, u"archived"_s};
        return order.indexOf(r.section);
    };
    const bool byCreation = m_sortBy == u"created";
    std::sort(next.begin(), next.end(), [&rank, byCreation](const Row &a, const Row &b) {
        if (rank(a) != rank(b))
            return rank(a) < rank(b);
        if (byCreation && a.created != b.created)
            return a.created > b.created;
        // What needs the user first: by when it came back to them.
        if ((a.cameBack > 0) != (b.cameBack > 0))
            return a.cameBack > 0;
        if (a.cameBack != b.cameBack)
            return a.cameBack > b.cameBack;
        if (a.activeNow != b.activeNow)
            return a.activeNow;
        return a.modified != b.modified ? a.modified > b.modified : a.path < b.path;
    });
    const qsizetype before = m_rows.size();
    applyRows(m_rows, next, [](const Row &r) { return r.path; }, [](const Row &a, const Row &b) { return a == b; });
    scheduleWake(now);
    if (archived != m_archivedCount || pinned != m_pinnedCount || settled != m_settledCount
        || snoozed != m_snoozedCount || before != m_rows.size()) {
        m_archivedCount = archived;
        m_pinnedCount = pinned;
        m_settledCount = settled;
        m_snoozedCount = snoozed;
        Q_EMIT sectionsChanged();
    }
}

void ChatListModel::placeRow(Row &r, const Entry &e, const QDateTime &now)
{
    const codethreads::Facts facts{e.pinned, e.archived, r.asking || !r.failure.isEmpty()};
    const codethreads::Section section = codethreads::sectionOf(e.state, facts, now);
    // (The notebook's conversations and Active threads: "recent", as the AI chat has always said.)
    r.section = section == codethreads::Section::Active ? u"recent"_s : codethreads::sectionName(section);
    r.settled = section == codethreads::Section::Settled ? codethreads::formatTime(e.state.settled) : QString();
    r.snoozedUntil =
            section == codethreads::Section::Snoozed ? codethreads::formatTime(e.state.snoozedUntil) : QString();
}

void ChatListModel::scheduleWake(const QDateTime &now)
{
    QDateTime next;
    for (const Entry &e : std::as_const(m_all))
        if (e.state.snoozedUntil > now && (!next.isValid() || e.state.snoozedUntil < next))
            next = e.state.snoozedUntil;
    if (!next.isValid()) {
        m_wakeTimer.stop();
        return;
    }
    // (At most a day ahead at a time: a clock changed meanwhile is caught up with.)
    m_wakeTimer.start(int(std::clamp<qint64>(now.msecsTo(next) + 500, 500, 24 * 3600 * 1000)));
}

void ChatListModel::setShowSettled(bool show)
{
    if (m_showSettled == show)
        return;
    m_showSettled = show;
    Q_EMIT showSettledChanged();
    rebuild();
}

QVariant ChatListModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() < 0 || index.row() >= m_rows.size())
        return {};
    const Row &r = m_rows.at(index.row());
    const auto positions = [](const QList<int> &list) {
        QVariantList out;
        out.reserve(list.size());
        for (const int p : list)
            out.append(p);
        return out;
    };
    switch (role) {
    case PathRole: return r.path;
    case TitleRole: return r.title;
    case DateRole: return r.date;
    case DateLabelRole:
        return humanTime(r.modified, effectiveToday(QString(), workspace()), dates::uiLocaleOr(m_locale));
    case PreviewRole: return r.preview;
    case FromAiRole: return r.fromAi;
    case MessagesRole: return r.messages;
    case RunningRole:
    case QueuedRole: {
        const shell::Workspace *ws = workspace();
        if (!ws)
            return false;
        return role == RunningRole ? ws->chats()->isRunning(r.path) : ws->chats()->isQueued(r.path);
    }
    case PinnedRole: return r.pinned;
    case ArchivedRole: return r.archived;
    case SectionRole: return r.section;
    case AskingRole: return r.asking;
    case QuestionRole: return r.question;
    case FailureRole: return r.failure;
    case UnreadRole: return r.unread;
    case TitleMatchesRole: return positions(r.titleMatches);
    case MatchTextRole: return r.matchText;
    case MatchMatchesRole: return positions(r.matchMatches);
    case MatchLineRole: return r.matchLine;
    case ProjectRole: return r.project;
    case BranchRole: return r.branch;
    case WorktreeRole: return r.worktree;
    case SettledRole: return r.settled;
    case SnoozedUntilRole: return r.snoozedUntil;
    case AgeLabelRole: {
        const shell::Workspace *ws = workspace();
        return shortAge(r.modified, ws ? ws->now() : QDateTime::currentDateTime(), dates::uiLocaleOr(m_locale));
    }
    default: return {};
    }
}

QHash<int, QByteArray> ChatListModel::roleNames() const
{
    return {{PathRole, "path"},
            {TitleRole, "title"},
            {DateRole, "date"},
            {DateLabelRole, "dateLabel"},
            {PreviewRole, "preview"},
            {FromAiRole, "fromAi"},
            {MessagesRole, "messages"},
            {RunningRole, "running"},
            {QueuedRole, "queued"},
            {PinnedRole, "pinned"},
            {ArchivedRole, "archived"},
            {SectionRole, "section"},
            {AskingRole, "asking"},
            {QuestionRole, "question"},
            {FailureRole, "failure"},
            {UnreadRole, "unread"},
            {TitleMatchesRole, "titleMatches"},
            {MatchTextRole, "matchText"},
            {MatchMatchesRole, "matchMatches"},
            {MatchLineRole, "matchLine"},
            {ProjectRole, "project"},
            {BranchRole, "branch"},
            {WorktreeRole, "worktree"},
            {SettledRole, "settled"},
            {SnoozedUntilRole, "snoozedUntil"},
            {AgeLabelRole, "ageLabel"}};
}

int ChatListModel::rowOf(const QString &path) const
{
    const auto it = std::ranges::find_if(m_rows, [&path](const Row &r) { return r.path.compare(path, Qt::CaseInsensitive) == 0; });
    return rowIndex(m_rows, it);
}

QString ChatListModel::pathAt(int row) const
{
    return row >= 0 && row < m_rows.size() ? m_rows.at(row).path : QString();
}

QStringList ChatListModel::paths() const
{
    QStringList out;
    out.reserve(m_rows.size());
    for (const Row &r : m_rows)
        out << r.path;
    return out;
}

int ChatListModel::matchLineAt(int row) const
{
    return row >= 0 && row < m_rows.size() ? m_rows.at(row).matchLine : -1;
}

} // namespace brulion::content
