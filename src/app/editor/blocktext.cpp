#include "blocktext.h"

#include "calc/table.h"
#include "index/query.h"
#include "markdown/blockclipboard.h"
#include "markdown/frontmatter.h"
#include "markdown/inline.h"
#include "markdown/journal.h"
#include "markdown/notemode.h"
#include "markdown/properties.h"
#include "markdown/tasks.h"
#include "markdown/tokens.h"
#include "text/text.h"
#include "util/paths.h"
#include "webpicture/webpicture.h"

#include <QRegularExpression>

#include <algorithm>
#include <functional>

using namespace Qt::StringLiterals;

namespace brulion::editor {

namespace {

QStringView firstLineOf(QStringView body)
{
    const qsizetype nl = body.indexOf(u'\n');
    return nl < 0 ? body : body.first(nl);
}

/// "# Title" / "### T" at the start of a text (ATX heading marker followed by a space or end).
int atxLevel(QStringView line)
{
    qsizetype k = 0;
    while (k < line.size() && k < 3 && line[k] == u' ')
        ++k;
    int level = 0;
    while (k < line.size() && line[k] == u'#' && level < 7) {
        ++level;
        ++k;
    }
    if (level == 0 || level > 6)
        return 0;
    if (k < line.size() && line[k] != u' ' && line[k] != u'\t')
        return 0;
    return level;
}

/// "> [!note]- Title" -> {type, folded}.
std::optional<std::pair<QString, bool>> calloutHeader(QStringView line)
{
    static const QRegularExpression re(u"^[ ]{0,3}>[ \\t]?\\[!([A-Za-z0-9_-]+)\\]([+-]?)"_s);
    const auto m = re.matchView(line);
    if (!m.hasMatch())
        return std::nullopt;
    return std::pair{m.captured(1).toLower(), m.capturedView(2) == u"-"};
}

bool allLinesQuoted(QStringView body)
{
    return std::ranges::all_of(text::splitLines(body), [](const text::Line &l) {
        const QStringView t = QStringView(l.text).trimmed();
        return t.isEmpty() || t.startsWith(u'>');
    });
}

bool looksLikeTable(QStringView body)
{
    if (!body.contains(u'|'))
        return false; // most list items: no lines to split
    const QList<text::Line> lines = text::splitLines(body);
    return lines.size() >= 2 && lines[0].text.contains(u'|') && calc::parseDelimiterRow(lines[1].text).has_value()
           && calc::parseTable(body).has_value();
}

bool isImageExtension(QStringView target)
{
    // The same pictures paths::isPicturePath opens as a picture (PageView).
    return paths::isPicturePath(target.toString());
}

/// A Markdown picture `![x](target)` the editor shows as an embed: a path (no URL scheme) or a
/// picture from the internet; other URLs (ftp:, data:) stay text.
bool shownPictureTarget(QStringView target)
{
    if (webpicture::isWebUrl(target))
        return true;
    // A URL scheme ("ftp:", "data:", "mailto:") — not a Windows drive ("C:\").
    qsizetype i = 0;
    while (i < target.size()
           && (target[i].isLetterOrNumber() || target[i] == u'+' || target[i] == u'-' || target[i] == u'.')
           && target[i].unicode() < 128)
        ++i;
    return !(i > 1 && i < target.size() && target[i] == u':' && target[0].isLetter());
}

bool isAttachmentTarget(QStringView target)
{
    const qsizetype dot = target.lastIndexOf(u'.');
    if (dot < 0)
        return false;
    const QStringView ext = target.sliced(dot);
    // An Obsidian Excalidraw plugin drawing is shown as its drawing, not as a page.
    return !ext.contains(u'/')
           && (ext.compare(u".md", Qt::CaseInsensitive) != 0
               || target.endsWith(u".excalidraw.md", Qt::CaseInsensitive));
}

} // namespace

bool isDrawingTarget(QStringView target)
{
    return target.endsWith(u".svg", Qt::CaseInsensitive) || target.endsWith(u".excalidraw", Qt::CaseInsensitive)
           || target.endsWith(u".excalidraw.md", Qt::CaseInsensitive);
}

QString viewName(BlockView view)
{
    switch (view) {
    case BlockView::Text: return u"text"_s;
    case BlockView::Heading: return u"heading"_s;
    case BlockView::Code: return u"code"_s;
    case BlockView::Calc: return u"calc"_s;
    case BlockView::Query: return u"query"_s;
    case BlockView::Math: return u"math"_s;
    case BlockView::Mermaid: return u"mermaid"_s;
    case BlockView::Chart: return u"chart"_s;
    case BlockView::Table: return u"table"_s;
    case BlockView::Quote: return u"quote"_s;
    case BlockView::Callout: return u"callout"_s;
    case BlockView::Rule: return u"rule"_s;
    case BlockView::Frontmatter: return u"frontmatter"_s;
    case BlockView::Html: return u"html"_s;
    case BlockView::View: return u"view"_s;
    }
    return u"text"_s;
}

QString kindName(BlockKind kind)
{
    switch (kind) {
    case BlockKind::ListItem: return u"listItem"_s;
    case BlockKind::Paragraph: return u"paragraph"_s;
    case BlockKind::Heading: return u"heading"_s;
    case BlockKind::Code: return u"code"_s;
    case BlockKind::Table: return u"table"_s;
    case BlockKind::Quote: return u"quote"_s;
    case BlockKind::Callout: return u"callout"_s;
    case BlockKind::Rule: return u"rule"_s;
    case BlockKind::Html: return u"html"_s;
    case BlockKind::Frontmatter: return u"frontmatter"_s;
    }
    return u"paragraph"_s;
}

QString taskStatusName(std::optional<TaskStatus> status)
{
    if (!status)
        return {};
    switch (*status) {
    case TaskStatus::Todo: return u"todo"_s;
    case TaskStatus::Doing: return u"doing"_s;
    case TaskStatus::Done: return u"done"_s;
    case TaskStatus::Cancelled: return u"cancelled"_s;
    case TaskStatus::Deferred: return u"deferred"_s;
    }
    return {};
}

std::optional<TaskStatus> taskStatusFromName(QStringView name)
{
    if (name == u"todo")
        return TaskStatus::Todo;
    if (name == u"doing")
        return TaskStatus::Doing;
    if (name == u"done")
        return TaskStatus::Done;
    if (name == u"cancelled" || name == u"canceled")
        return TaskStatus::Cancelled;
    if (name == u"deferred")
        return TaskStatus::Deferred;
    return std::nullopt;
}

namespace {

bool isSpaceOrTab(QChar c)
{
    return c == u' ' || c == u'\t';
}

/// Nothing but spaces and tabs (or nothing at all).
bool isBlank(QStringView s)
{
    return std::ranges::all_of(s, isSpaceOrTab);
}

/// The index after the spaces and tabs `line` starts with.
qsizetype indentEnd(QStringView line)
{
    qsizetype k = 0;
    while (k < line.size() && isSpaceOrTab(line[k]))
        ++k;
    return k;
}

/// The length of the run of `marker` at index `from` of `line`.
qsizetype markerRun(QStringView line, qsizetype from, QChar marker)
{
    qsizetype n = 0;
    while (from + n < line.size() && line[from + n] == marker)
        ++n;
    return n;
}

/// An opening code fence line (markdown's fenceOpen()): 3+ backticks or tildes after any
/// spaces and tabs; a backtick fence's info string has no backtick. Returns the fence character
/// and the run length, or nullopt.
std::optional<std::pair<QChar, int>> openingFence(QStringView line)
{
    const qsizetype k = indentEnd(line);
    if (k >= line.size() || (line[k] != u'`' && line[k] != u'~'))
        return std::nullopt;
    const QChar marker = line[k];
    const qsizetype n = markerRun(line, k, marker);
    if (n < 3 || (marker == u'`' && line.sliced(k + n).contains(u'`')))
        return std::nullopt;
    return std::pair{marker, int(n)};
}

/// The run length when `line` is a closing fence of `marker` (markdown's isFenceClose(): spaces
/// and tabs before and after a run of 3+ markers and nothing else — a no-break space or any
/// other character makes it a code line), else 0.
int closingFenceRun(QStringView line, QChar marker)
{
    const qsizetype k = indentEnd(line);
    const qsizetype run = markerRun(line, k, marker);
    return run >= 3 && isBlank(line.sliced(k + run)) ? int(run) : 0;
}

/// Lines a code block keeps hidden after its closing fence: blank lines, a standalone block id
/// (`^kod123`, Obsidian; Brulion writes it there for code blocks) and `key:: value` properties
/// (Logseq's `id:: …`, `collapsed:: true`). Indented by spaces and tabs only, as the parser reads
/// them: after a no-break space they are text.
bool isMetadataLine(QStringView line)
{
    const QStringView t = line.sliced(indentEnd(line));
    return t.isEmpty() || !markdown::standaloneBlockId(t).isEmpty() || markdown::matchPropertyLine(t).has_value();
}

} // namespace

std::optional<Fence> parseFence(QStringView body)
{
    const QList<text::Line> lines = text::splitLines(body);
    const QString &first = lines.first().text;
    // Brulion's parser accepts a fence at any indentation (also inside list items), unlike
    // CommonMark's three spaces; the editor has to agree or a code block would render as text.
    const auto open = openingFence(first);
    if (!open)
        return std::nullopt;
    Fence f;
    f.openLine = first;
    f.marker = open->first;
    f.length = open->second;
    const QString info = first.sliced(indentEnd(first) + f.length).trimmed();
    f.lang = info.section(u' ', 0, 0, QString::SectionSkipEmpty).toLower();
    // Strip attribute braces of "{.lang}" style info strings.
    if (f.lang.startsWith(u'{'))
        f.lang.clear();
    f.innerOffset = int(lines.size() > 1 ? lines[1].start : first.size());
    // The first closing line ends the block, as in the core parser: lines after it are not code
    // (a block id, properties or more text of a list item).
    QStringList inner;
    QStringList after;
    for (qsizetype i = 1; i < lines.size(); ++i) {
        const QString &line = lines[i].text;
        if (f.closed) {
            after.append(line);
            f.onlyMetadataAfter = f.onlyMetadataAfter && isMetadataLine(line);
        } else if (closingFenceRun(line, f.marker) >= f.length) {
            f.closed = true;
            f.closeLine = line;
        } else {
            inner.append(line);
        }
    }
    f.inner = inner.join(u'\n');
    f.after = after.join(u'\n');
    return f;
}

namespace {

/// A fence still open after the last of `lines`: its character, length and opening line.
struct OpenFence {
    QChar marker;
    int length = 0;
    qsizetype line = -1;
};

/// The line closing the display formula that `lines[k]` opens, or -1 (the core parser's rule,
/// SYNTAX §11): a line that is only `$$` runs to the next line that is only `$$` unless a blank
/// line comes first; the lines between are formula, a fence-like line too.
qsizetype displayMathEnd(const QList<text::Line> &lines, qsizetype k)
{
    if (QStringView(lines[k].text).trimmed() != u"$$")
        return -1;
    for (qsizetype j = k + 1; j < lines.size(); ++j) {
        const QStringView t = lines[j].text;
        if (isBlank(t))
            return -1;
        if (t.trimmed() == u"$$")
            return j;
    }
    return -1;
}

/// Scans `lines` like the core parser: an opening fence line outside a fence (and outside a
/// display formula), the first matching closing line inside one.
std::optional<OpenFence> openFenceAtEnd(const QList<text::Line> &lines)
{
    std::optional<OpenFence> open;
    for (qsizetype i = 0; i < lines.size(); ++i) {
        if (open) {
            if (closingFenceRun(lines[i].text, open->marker) >= open->length)
                open.reset();
        } else if (const qsizetype end = displayMathEnd(lines, i); end >= 0) {
            i = end;
        } else if (const auto o = openingFence(lines[i].text)) {
            open = OpenFence{o->first, o->second, i};
        }
    }
    return open;
}

} // namespace

QString missingClosingFence(QStringView body)
{
    const auto open = openFenceAtEnd(text::splitLines(body));
    return open ? QString(open->length, open->marker) : QString();
}

QString loneFenceClosed(const markdown::BlockEntry &e)
{
    if ((e.kind != BlockKind::Code && e.kind != BlockKind::ListItem) || e.body.contains(u'\n')
        || e.body.contains(u'\r'))
        return {};
    // One line: an opening fence there is never closed.
    const auto open = openingFence(e.body);
    return open ? e.body + u'\n' + QString(open->second, open->first) : QString();
}

bool loneFenceRunsOn(const markdown::BlockDocument &doc, int row)
{
    if (row < 0 || row + 1 >= doc.count())
        return false;
    return doc.at(row).kind != BlockKind::ListItem || doc.hasChildren(row);
}

namespace {

/// The views of fenced code (code, calc, query, math, mermaid, chart): their fence lines are hidden.
bool isFencedView(BlockView view)
{
    return view == BlockView::Code || view == BlockView::Calc || view == BlockView::Query || view == BlockView::Math
           || view == BlockView::Mermaid || view == BlockView::Chart || view == BlockView::View;
}

/// A fence line rewritten to `length` markers, keeping its indentation and info string.
QString fenceLineWithLength(QStringView line, QChar marker, int length)
{
    const qsizetype start = indentEnd(line);
    const qsizetype end = start + markerRun(line, start, marker);
    return line.first(start).toString() + QString(length, marker) + line.sliced(end).toString();
}

/// The longest run of `marker` on a line of `inner` that would close a fence of that length or
/// shorter; the opening fence has to be longer.
int longestClosingFence(QStringView inner, QChar marker)
{
    int longest = 0;
    for (const text::Line &line : text::splitLines(inner))
        longest = std::max(longest, closingFenceRun(line.text, marker));
    return longest;
}

/// `body`, the edited text of a block that was `before`, without a fence left open at its end
/// (it would run on into the following blocks of the saved file). Fence lines typed in a text
/// block behave as a pair:
///   * an opening fence made longer (```` ``` ```` + one more backtick) lengthens the closing
///     fence after it on the last line;
///   * a removed opening fence (Backspace over ```` ``` ````, its line deleted) removes the
///     closing fence on the last line, which would open a fence itself now;
///   * otherwise (a fence opened, a closing fence changed or deleted) a closing fence is appended.
QString withFenceClosed(const QString &body, const QString &before)
{
    const QList<text::Line> lines = text::splitLines(body);
    const auto open = openFenceAtEnd(lines);
    if (!open)
        return body;
    const qsizetype last = lines.size() - 1;
    if (closingFenceRun(lines[last].text, open->marker) > 0) {
        const TextDelta delta = TextDelta::between(before, body);
        const bool lastLineKept = delta.from + delta.inserted.size() < lines[last].start;
        if (open->line < last && lastLineKept)
            return body.left(lines[last].start) + fenceLineWithLength(lines[last].text, open->marker, open->length);
        if (open->line == last && last > 0 && missingClosingFence(before).isEmpty()
            && (lastLineKept || lines.size() < text::splitLines(before).size()))
            return body.left(lines[last - 1].start + lines[last - 1].text.size());
    }
    return body + u'\n' + QString(open->length, open->marker);
}

} // namespace

BlockShape shapeOf(const markdown::BlockEntry &e)
{
    BlockShape s;
    s.task = e.taskStatus;
    s.editText = e.body;
    s.headingLevel = e.headingLevel;
    s.lang = e.lang;
    const auto fenced = [&](const Fence &f) {
        s.lang = f.lang;
        // ```math / ```latex / ```tex: a formula block (docs/SYNTAX.md §11); ```mermaid: a diagram
        // (docs/SYNTAX.md §11 "Mermaid diagrams"); ```chart: a chart (docs/SYNTAX.md §9 "Charts");
        // ```dataview: an Obsidian Dataview query, shown like ```query (§10 "Dataview queries");
        // ```base: an Obsidian base, a database view (§10 "Obsidian Bases").
        const bool math = f.lang == u"math" || f.lang == u"latex" || f.lang == u"tex";
        s.view = math                                                               ? BlockView::Math
                 : f.lang == u"calc"                                                ? BlockView::Calc
                 : f.lang == u"query" || f.lang == u"dataview" || f.lang == u"base" ? BlockView::Query
                 : f.lang == u"mermaid"                                             ? BlockView::Mermaid
                 : f.lang == u"chart"                                               ? BlockView::Chart
                 : f.lang == u"view"                                                ? BlockView::View
                                                                                    : BlockView::Code;
        s.editOffset = f.innerOffset;
        if (f.closed && !f.onlyMetadataAfter) {
            // More text after the closing fence (a list item with a description, a second fence):
            // hiding it would hide text, so everything after the opening line is edited as it is
            // — the closing fence included, never widened (bodyWithEditText()).
            s.editText = e.body.sliced(f.innerOffset);
            s.editSuffix = 0;
            return;
        }
        s.editText = f.inner;
        // Body = open + '\n' + inner + '\n' + close + after ("```\n```": no inner line at all);
        // a block id or properties after the closing fence stay hidden with it.
        s.editSuffix = int(e.body.size() - f.innerOffset - f.inner.size());
    };
    // A lone opening fence ("```calc" being typed) stays text until Enter turns it into a block.
    const auto lone = [&](const Fence &f) { return !f.closed && !e.body.contains(u'\n'); };
    switch (e.kind) {
    case BlockKind::Heading:
        s.view = BlockView::Heading;
        return s;
    case BlockKind::Code:
        if (const auto f = parseFence(e.body); !f)
            s.view = BlockView::Code;
        else if (lone(*f))
            s.view = BlockView::Text;
        else
            fenced(*f);
        return s;
    case BlockKind::Table: s.view = BlockView::Table; return s;
    case BlockKind::Quote: s.view = BlockView::Quote; return s;
    case BlockKind::Callout: {
        s.view = BlockView::Callout;
        if (const auto h = calloutHeader(firstLineOf(e.body))) {
            s.calloutType = h->first;
            s.calloutFolded = h->second;
        }
        return s;
    }
    case BlockKind::Rule: s.view = BlockView::Rule; return s;
    case BlockKind::Html: s.view = BlockView::Html; return s;
    case BlockKind::Frontmatter: {
        s.view = BlockView::Frontmatter;
        const QList<text::Line> lines = text::splitLines(e.body);
        if (lines.size() >= 2 && lines.first().text.trimmed() == u"---") {
            const QString last = lines.last().text.trimmed();
            const bool closed = last == u"---" || last == u"...";
            s.editOffset = int(lines.first().text.size() + 1);
            const qsizetype innerEnd = closed ? lines.last().start - (lines.size() > 2 ? 1 : 0) : e.body.size();
            if (closed && lines.size() == 2) {
                // "---\n---": empty YAML.
                s.editOffset = int(lines.first().text.size());
                s.editText.clear();
                s.editSuffix = int(e.body.size() - s.editOffset);
            } else {
                s.editText = e.body.mid(s.editOffset, innerEnd - s.editOffset);
                s.editSuffix = int(e.body.size() - s.editOffset - s.editText.size());
            }
        }
        return s;
    }
    case BlockKind::Paragraph: s.view = BlockView::Text; return s;
    case BlockKind::ListItem: break;
    }

    // List items: the body may itself be a fence, a table, a heading, a quote or a callout
    // (Logseq writes everything inside list items).
    if (const auto f = parseFence(e.body); f && !lone(*f)) {
        fenced(*f);
        return s;
    }
    if (looksLikeTable(e.body)) {
        s.view = BlockView::Table;
        return s;
    }
    const QStringView first = firstLineOf(e.body);
    if (first.trimmed().startsWith(u'>') && allLinesQuoted(e.body)) {
        if (const auto h = calloutHeader(first)) {
            s.view = BlockView::Callout;
            s.calloutType = h->first;
            s.calloutFolded = h->second;
        } else {
            s.view = BlockView::Quote;
        }
        return s;
    }
    if (const auto marker = markdown::matchTaskMarker(e.body, 0)) {
        s.task = marker->status;
        s.editOffset = int(marker->contentStart);
        s.editText = e.body.sliced(marker->contentStart);
    }
    if (const int level = atxLevel(firstLineOf(s.editText)); level > 0) {
        s.view = BlockView::Heading;
        s.headingLevel = level;
    }
    return s;
}

bool hasFilingDate(const QString &body)
{
    using markdown::TokenKind;
    const QList<markdown::Token> tokens = markdown::findTokens(markdown::maskInlineCode(body));
    return std::ranges::any_of(tokens, [](const markdown::Token &t) {
        return t.kind == TokenKind::Due || t.kind == TokenKind::Scheduled || t.kind == TokenKind::Planning;
    });
}

QString bodyWithEditText(const markdown::BlockEntry &e, const QString &editText)
{
    const BlockShape s = shapeOf(e);
    if (editText == s.editText)
        return e.body; // nothing edited: no hidden byte is rewritten either
    QString head = e.body.left(s.editOffset);
    QString tail = e.body.right(s.editSuffix);
    QString out;
    if (isFencedView(s.view) || s.view == BlockView::Frontmatter) {
        // The fence lines are hidden, so every line typed between them is code. A line that would
        // close the fence (``` alone on its line, say, when writing about fenced code) must not
        // end the block: widen the opening and closing fence past the longest such line. Keeping
        // the wider fence is harmless when that line is removed again. Only a fence the editor
        // hides as closed is widened: in a fence that is not closed yet a typed closing line
        // closes it, and a body with text after its closing fence shows that fence as text.
        const auto f = parseFence(e.body);
        if (f && f->closed && f->onlyMetadataAfter) {
            const int needed = longestClosingFence(editText, f->marker) + 1;
            if (needed > f->length) {
                // head = the opening line + '\n'; tail = ['\n'] + the closing line + ['\n' + after].
                head = fenceLineWithLength(f->openLine, f->marker, needed) + head.sliced(f->openLine.size());
                if (closingFenceRun(f->closeLine, f->marker) < needed) {
                    const qsizetype at = tail.startsWith(u'\n') ? 1 : 0;
                    tail = tail.first(at) + fenceLineWithLength(f->closeLine, f->marker, needed)
                           + tail.sliced(at + f->closeLine.size());
                }
            }
        }
        // Keep the hidden fence lines on lines of their own.
        if (!head.isEmpty() && !head.endsWith(u'\n'))
            head += u'\n';
        out = head + editText;
        if (!tail.isEmpty())
            out += (tail.startsWith(u'\n') ? QString() : u"\n"_s) + tail;
    } else {
        if (!head.isEmpty() && !editText.isEmpty() && !head.endsWith(u' ') && !head.endsWith(u'\t'))
            head += u' ';
        out = head + editText + tail;
    }
    // A fence this edit leaves open is closed (withFenceClosed()): an unclosed fence would run
    // on into the following blocks of the saved file (a paragraph's, to the end of the page; a
    // list item's, over its children). Not for a lone opening fence line ("```js" being typed:
    // Enter makes it a code block), for a body that ended inside an open fence already (written
    // elsewhere: a typed closing line closes it), for frontmatter or HTML.
    if (s.view != BlockView::Frontmatter && s.view != BlockView::Html && out.contains(u'\n')
        && (!e.body.contains(u'\n') || missingClosingFence(e.body).isEmpty()))
        out = withFenceClosed(out, e.body);
    return out;
}

QString withoutTaskMarker(const markdown::BlockEntry &e)
{
    if (e.kind != BlockKind::ListItem)
        return e.body;
    if (const auto marker = markdown::matchTaskMarker(e.body, 0))
        return e.body.sliced(marker->contentStart);
    return e.body;
}

QList<Heading> documentHeadings(const markdown::BlockDocument &doc, QList<int> *rows)
{
    QList<Heading> out;
    for (int i = 0; i < doc.count(); ++i) {
        const BlockShape s = shapeOf(doc.at(i));
        if (s.view != BlockView::Heading || s.headingLevel <= 0)
            continue;
        out.append(Heading{s.headingLevel, firstLineOf(s.editText).toString(), doc.at(i).line});
        if (rows)
            rows->append(i);
    }
    return out;
}

QString plainTextOf(const markdown::BlockEntry &e, int maxLength)
{
    const BlockShape s = shapeOf(e);
    if (s.view == BlockView::Rule)
        return u"―"_s;
    QString t = isFencedView(s.view) ? s.editText : markdown::stripTokens(s.editText);
    // Heading markers, quote markers; links, emphasis and code marks (markdown::stripInlineMarkup,
    // shared with "Copy as plain text"); property lines.
    static const QRegularExpression heading(u"^\\s{0,3}#{1,6}\\s+"_s);
    static const QRegularExpression quote(u"(^|\\n)\\s*>\\s?(\\[![^\\]]*\\][+-]?\\s*)?"_s);
    static const QRegularExpression props(u"(^|\\n)[A-Za-z0-9_-]+::[^\\n]*"_s);
    t.replace(heading, QString());
    t.replace(quote, u"\\1"_s);
    t = markdown::stripInlineMarkup(t);
    t.replace(props, u"\\1"_s);
    t = t.simplified();
    if (maxLength > 0 && t.size() > maxLength)
        t = t.left(maxLength - 1).trimmed() + u'…';
    return t;
}

// ---------------------------------------------------------------------------------------------

QVariantMap queryInfo(QStringView source)
{
    static const QRegularExpression filterRe(u"^(-?)([\\p{L}\\p{N}_-]+)::?(.+)$"_s);
    QVariantList filters;
    QStringList terms;
    const auto addWord = [&](QStringView w) {
        if (w.isEmpty())
            return;
        if (const auto m = filterRe.matchView(w); m.hasMatch()) {
            filters.append(QVariantMap{{u"key"_s, m.captured(2).toLower()},
                                       {u"value"_s, m.captured(3)},
                                       {u"negated"_s, !m.capturedView(1).isEmpty()}});
        } else if (w.size() >= 2 && w.startsWith(u'"') && w.endsWith(u'"')) {
            terms.append(w.sliced(1, w.size() - 2).toString());
        } else {
            terms.append(w.toString());
        }
    };
    // Words end at whitespace outside double quotes (a quoted phrase is one word, quotes included).
    bool quoted = false;
    qsizetype start = 0;
    for (qsizetype i = 0; i < source.size(); ++i) {
        const QChar c = source[i];
        if (c == u'"') {
            quoted = !quoted;
        } else if (!quoted && (c == u' ' || c == u'\t' || c == u'\n' || c == u'\r')) {
            addWord(source.sliced(start, i - start));
            start = i + 1;
        }
    }
    addWord(source.sliced(start));
    // A query with `view:` is drawn as a database view (DatabaseView): its kind.
    QString view;
    if (source.contains(u"view:", Qt::CaseInsensitive) || source.contains(u"widok:", Qt::CaseInsensitive)) {
        if (const auto parsed = parseQuery(source.toString());
            std::holds_alternative<Query>(parsed) && std::get<Query>(parsed).view != QueryView::None)
            view = u"query"_s;
    }
    return {{u"source"_s, source.toString()}, {u"filters"_s, filters}, {u"terms"_s, terms}, {u"view"_s, view}};
}

QVariantMap pagePropertyMap(const markdown::PageProperty &p)
{
    return {{u"key"_s, p.key},
            {u"value"_s, p.text},
            {u"type"_s, markdown::propertyTypeName(p.type)},
            {u"source"_s, markdown::propertySourceName(p.source)},
            {u"raw"_s, p.value},
            {u"items"_s, p.items},
            {u"empty"_s, p.empty},
            {u"editable"_s, p.editable},
            {u"multiline"_s, p.multiline},
            {u"linkDate"_s, p.linkDate}};
}

QVariantList frontmatterProperties(const QString &body)
{
    QVariantList out;
    for (const markdown::PageProperty &p : markdown::readPageProperties(body).items)
        out.append(pagePropertyMap(p));
    return out;
}

QVariantMap frontmatterPropertiesInfo(const QString &body)
{
    const markdown::PageProperties props = markdown::readPageProperties(body);
    const std::optional<markdown::PagePropertyBlock> &block = props.yaml ? props.yaml : props.logseq;
    if (!block)
        return {};
    return {{u"source"_s, markdown::propertySourceName(block->source)},
            {u"editable"_s, block->editable},
            {u"problem"_s, block->problem},
            {u"canAdd"_s, block->editable}};
}

bool onlyNoteModeKey(const QString &body)
{
    if (!body.trimmed().startsWith(u"---"))
        return false;
    QString content = body;
    if (!content.endsWith(u'\n'))
        content += u'\n';
    const auto fm = markdown::findFrontmatter(content);
    if (!fm)
        return false;
    // One line `brulion: …` at column 0 and blank lines: a comment, a nested value or text the
    // YAML parser skips is the user's and keeps the block visible.
    int lines = 0;
    for (const text::Line &l : text::splitLines(fm->yaml)) {
        if (l.text.trimmed().isEmpty())
            continue;
        if (++lines > 1 || l.text.front().isSpace())
            return false;
    }
    QStringList keys;
    markdown::parseYaml(fm->yaml, &keys);
    return keys == QStringList{markdown::NoteModeKey.toString()};
}

QString retargetWebPicture(const QString &body, const QString &url, const QString &path)
{
    if (url.isEmpty() || path.isEmpty() || !body.contains(u"!["))
        return body;
    QString encoded;
    for (const QChar c : path) {
        switch (c.unicode()) {
        case ' ': encoded += u"%20"_s; break;
        case '(': encoded += u"%28"_s; break;
        case ')': encoded += u"%29"_s; break;
        case '%': encoded += u"%25"_s; break;
        case '#': encoded += u"%23"_s; break;
        case '<': encoded += u"%3C"_s; break;
        case '>': encoded += u"%3E"_s; break;
        default: encoded += c;
        }
    }
    QList<Link> links = markdown::extractInline(body).links;
    std::ranges::sort(links, std::ranges::greater{}, &Link::from);
    QString out = body;
    for (const Link &link : std::as_const(links)) {
        // The target as the parser read it (escapes removed), as embedsOf() names the picture.
        if (link.from < 0 || link.to > body.size() || link.target.trimmed() != url)
            continue;
        const QStringView token = QStringView(body).sliced(link.from, link.to - link.from);
        if (link.kind == LinkKind::Embed) {
            // `![[https://…|alias]]`: the vault path as written in wiki links (not encoded).
            const qsizetype at = token.indexOf(url);
            if (at >= 3)
                out.replace(link.from + at, url.size(), path);
            continue;
        }
        if (link.kind != LinkKind::Markdown || body[link.from] != u'!')
            continue;
        // Exactly the destination the parser read — never the alt text or a title naming the
        // URL; a destination with backslash escapes is replaced as a whole.
        const markdown::MarkdownDestination dest = markdown::markdownDestination(token);
        if (dest.from < 0)
            continue;
        out.replace(link.from + dest.from, dest.to - dest.from, encoded);
    }
    return out;
}

bool showsEmbeds(BlockView view)
{
    return view == BlockView::Text || view == BlockView::Heading || view == BlockView::Quote
           || view == BlockView::Callout;
}

QStringList pastedWebPictures(QStringView pasted, const QStringList &before, const QStringList &after)
{
    QStringList out;
    for (const Embed &em : embedsOf(pasted)) {
        if (em.web && after.contains(em.target) && !before.contains(em.target) && !out.contains(em.target))
            out.append(em.target);
    }
    return out;
}

QList<Embed> embedsOf(QStringView body)
{
    QList<Embed> out;
    const markdown::InlineScan scan = markdown::extractInline(body);
    for (const Link &link : scan.links) {
        if (link.kind == LinkKind::Embed && webpicture::isWebUrl(link.target)) {
            out.append({link.target, link.display, true, true, {}}); // `![[https://…]]` (Obsidian has none)
        } else if (link.kind == LinkKind::Embed && isAttachmentTarget(link.target)) {
            out.append({link.target, link.display, isImageExtension(link.target), false, link.heading});
        } else if (link.kind == LinkKind::Markdown && link.from >= 0 && link.from < body.size()
                   && body[link.from] == u'!' && shownPictureTarget(link.target)) {
            const bool web = webpicture::isWebUrl(link.target);
            out.append({link.target, link.display, web || isImageExtension(link.target), web,
                        web ? QString() : link.heading});
        }
    }
    return out;
}

QList<Transclusion> transclusionsOf(QStringView body)
{
    QList<Transclusion> out;
    if (!body.contains(u"![[") && !body.contains(u"!(("))
        return out;
    const markdown::InlineScan scan = markdown::extractInline(body);
    for (const Link &link : scan.links) {
        Transclusion t;
        if (link.kind == LinkKind::BlockEmbed) {
            if (link.blockId.isEmpty())
                continue;
            t.kind = Transclusion::Kind::Block;
            t.blockId = link.blockId;
            t.blockRef = true;
        } else if (link.kind == LinkKind::Embed && !isAttachmentTarget(link.target)
                   && !webpicture::isWebUrl(link.target)) {
            t.target = link.target;
            t.display = link.display;
            if (!link.blockId.isEmpty()) {
                t.kind = Transclusion::Kind::Block;
                t.blockId = link.blockId;
            } else if (!link.heading.isEmpty()) {
                t.kind = Transclusion::Kind::Heading;
                t.heading = link.heading;
            } else if (link.target.isEmpty()) {
                continue; // "![[#]]"
            }
        } else {
            continue;
        }
        out.append(t);
    }
    return out;
}

bool onlyEmbeds(QStringView body, bool transclusions)
{
    if (!body.contains(u"![") && !body.contains(u"!(("))
        return false; // no embed at all: no need to scan (called for every rendered block)
    QString rest = body.toString();
    bool any = false;
    // Blank out the embeds from the end so offsets stay valid.
    QList<Link> links = markdown::extractInline(body).links;
    std::ranges::sort(links, std::ranges::greater{}, &Link::from);
    for (const Link &link : std::as_const(links)) {
        const bool attachment =
                (link.kind == LinkKind::Embed && (isAttachmentTarget(link.target) || webpicture::isWebUrl(link.target)))
                || (link.kind == LinkKind::Markdown && link.from >= 0 && link.from < body.size()
                    && body[link.from] == u'!' && shownPictureTarget(link.target));
        const bool transclusion =
                transclusions
                && ((link.kind == LinkKind::Embed && !isAttachmentTarget(link.target)
                     && !webpicture::isWebUrl(link.target)
                     && (!link.target.isEmpty() || !link.heading.isEmpty() || !link.blockId.isEmpty()))
                    || link.kind == LinkKind::BlockEmbed);
        if ((!attachment && !transclusion) || link.from < 0 || link.to > rest.size())
            continue;
        rest.remove(link.from, link.to - link.from);
        any = true;
    }
    return any && markdown::stripTokens(rest).trimmed().isEmpty();
}

// ---------------------------------------------------------------------------------------------

QVariantMap tokenChip(const QString &body, const QString &url, int offset, bool isTask, const VaultConfig &config)
{
    static const QRegularExpression link(u"^(date|reminder|recur|prio|day):(\\d+)-(\\d+)$"_s);
    const auto m = link.match(url);
    if (!m.hasMatch())
        return {};
    const QString scheme = m.captured(1);
    const qsizetype from = m.captured(2).toLongLong() + offset;
    const qsizetype to = m.captured(3).toLongLong() + offset;
    QVariantMap out{{u"from"_s, int(from)}, {u"to"_s, int(to)},         {u"isTask"_s, isTask}, {u"alarm"_s, false},
                    {u"rule"_s, QString()}, {u"priority"_s, QString()}, {u"logseq"_s, false}};
    if (scheme == u"day") {
        const auto day = markdown::journalLinkAt(body, from, to, config);
        if (!day)
            return {};
        const QString date = day->date.toString(u"yyyy-MM-dd"_s);
        out.insert({{u"from"_s, int(day->from)},
                    {u"to"_s, int(day->to)},
                    {u"kind"_s, u"day"_s},
                    {u"at"_s, date},
                    {u"date"_s, date},
                    {u"time"_s, QString()},
                    {u"target"_s, day->target}});
        return out;
    }
    const auto t = markdown::tokenAt(body, from, to);
    if (!t)
        return {};
    using markdown::TokenKind;
    QString kind;
    switch (t->kind) {
    case TokenKind::Due: kind = u"due"_s; break;
    case TokenKind::Scheduled: kind = u"scheduled"_s; break;
    case TokenKind::Start: kind = u"start"_s; break;
    case TokenKind::Created: kind = u"created"_s; break;
    case TokenKind::Done: kind = u"done"_s; break;
    case TokenKind::Cancelled: kind = u"cancelled"_s; break;
    case TokenKind::Reminder:
    case TokenKind::ReminderCompat: kind = u"reminder"_s; break;
    case TokenKind::Recurrence: kind = u"recurrence"_s; break;
    case TokenKind::Priority:
    case TokenKind::LogseqPriority: kind = u"priority"_s; break;
    default: return {};
    }
    out.insert({{u"from"_s, int(t->from)}, {u"to"_s, int(t->to)}, {u"kind"_s, kind}});
    if (t->hasDate()) {
        out.insert({{u"at"_s, t->spec().toString()},
                    {u"date"_s, t->date.toString(u"yyyy-MM-dd"_s)},
                    {u"time"_s, t->time ? t->time->toString(u"HH:mm"_s) : QString()},
                    {u"alarm"_s, t->alarm}});
    }
    if (kind == u"reminder") {
        const auto [priority, logseq] = markdown::blockPriority(body);
        out.insert({{u"rule"_s, markdown::blockRecurrence(body)},
                    {u"priority"_s, markdown::priorityName(priority)},
                    {u"logseq"_s, logseq}});
    } else if (kind == u"recurrence") {
        out.insert(u"rule"_s, t->canonical);
    } else if (kind == u"priority") {
        out.insert({{u"priority"_s, markdown::priorityName(t->priority)},
                    {u"logseq"_s, t->kind == TokenKind::LogseqPriority}});
    }
    if (const auto ref = markdown::tokenRefAt(body, t->from, t->to))
        out.insert(u"ref"_s, tokenRefToMap(*ref));
    return out;
}

QVariantMap tokenRefToMap(const markdown::TokenRef &ref)
{
    return {{u"kind"_s, int(ref.kind)},
            {u"value"_s, ref.value},
            {u"ordinal"_s, ref.ordinal},
            {u"defaultTime"_s, ref.defaultTime.isValid() ? ref.defaultTime.toString(u"HH:mm"_s) : QString()}};
}

std::optional<markdown::TokenRef> tokenRefFromMap(const QVariantMap &map)
{
    bool ok = false;
    const int kind = map.value(u"kind"_s).toInt(&ok);
    const QString value = map.value(u"value"_s).toString();
    if (!ok || kind < 0 || kind > int(markdown::TokenKind::Planning) || value.isEmpty())
        return std::nullopt;
    return markdown::TokenRef{.kind = markdown::TokenKind(kind),
                              .value = value,
                              .ordinal = std::max(0, map.value(u"ordinal"_s).toInt()),
                              .defaultTime = QTime::fromString(map.value(u"defaultTime"_s).toString(), u"HH:mm"_s)};
}

QString insertTokenAt(const QString &text, int cursor, const QString &token, int *newCursor)
{
    const int c = std::clamp(cursor, 0, int(text.size()));
    const QString before = text.left(c);
    const QString after = text.mid(c);
    const bool spaceBefore = !before.isEmpty() && !before.back().isSpace();
    const bool spaceAfter = after.isEmpty() || !after.front().isSpace();
    const QString inserted = (spaceBefore ? u" "_s : QString()) + token + (spaceAfter ? u" "_s : QString());
    if (newCursor)
        *newCursor = int(before.size() + inserted.size());
    return before + inserted + after;
}

// ---------------------------------------------------------------------------------------------

QVariantMap CompletionTrigger::toMap() const
{
    return {{u"mode"_s, mode}, {u"filter"_s, filter}, {u"from"_s, from},
            {u"to"_s, to},     {u"token"_s, token},   {u"closing"_s, closing}};
}

CompletionTrigger CompletionTrigger::fromMap(const QVariantMap &map)
{
    return {.mode = map.value(u"mode"_s).toString(),
            .filter = map.value(u"filter"_s).toString(),
            .from = map.value(u"from"_s, -1).toInt(),
            .to = map.value(u"to"_s, -1).toInt(),
            .token = map.value(u"token"_s).toString(),
            .closing = map.value(u"closing"_s).toString()};
}

namespace {
/// The `{{` at `at` of `line` opens something (no backslash before it).
bool opensAt(QStringView line, qsizetype at)
{
    return at == 0 || line[at - 1] != u'\\';
}
} // namespace

CompletionTrigger completionTriggerAt(QStringView text, int cursor)
{
    if (cursor < 0 || cursor > text.size())
        return {};
    const qsizetype lineStart = text.first(cursor).lastIndexOf(u'\n') + 1;
    const QStringView before = text.sliced(lineStart, cursor - lineStart);
    qsizetype lineEnd = text.indexOf(u'\n', cursor);
    if (lineEnd < 0)
        lineEnd = text.size();
    const QStringView after = text.sliced(cursor, lineEnd - cursor);

    // Nothing inside inline code: the masked line differs from the line at the cursor.
    if (const qsizetype k = cursor - lineStart - 1; k >= 0) {
        const QStringView line = text.sliced(lineStart, lineEnd - lineStart);
        if (markdown::maskInlineCode(line).at(k) != line[k] || line.first(k + 1).count(u'`') % 2 == 1)
            return {};
    }

    const auto result = [&](const QString &mode, qsizetype fromInLine, qsizetype filterStart, const QString &token) {
        return CompletionTrigger{.mode = mode,
                                 .filter = before.sliced(filterStart).toString(),
                                 .from = int(lineStart + fromInLine),
                                 .to = cursor,
                                 .token = token,
                                 .closing = {}};
    };
    // Pages and blocks: `m` captured the `!` of an embed and the target typed so far; the rest of
    // the target after the cursor up to its closing `]]`, `|` or `))` (`rest`) is replaced too.
    const auto target = [&](const QString &mode, const QRegularExpressionMatch &m, const QString &token,
                            const QRegularExpression &rest) {
        CompletionTrigger t = result(mode, m.capturedStart(2), m.capturedStart(2),
                                     m.capturedView(1).isEmpty() ? token : u'!' + token);
        if (const auto r = rest.matchView(after); r.hasMatch()) {
            t.to = int(cursor + r.capturedLength(1));
            t.closing = r.captured(2);
        }
        return t;
    };

    // {{macros of extensions: `{{` or `{{ext:` and what is typed of `extension/name`
    // (docs/SYNTAX.md §13 "Macros"); a `}}` already after the caret is kept.
    {
        static const QRegularExpression re =
                text::unicodeRegex(u"\\{\\{[ \\t]*((?:[Ee][Xx][Tt]:)?)([\\p{L}\\p{N}_\\-./]*)$"_s);
        static const QRegularExpression rest = text::unicodeRegex(u"^([^{}\\n]*)(\\}\\})"_s);
        if (const auto m = re.matchView(before); m.hasMatch() && opensAt(before, m.capturedStart(0))) {
            CompletionTrigger t = result(u"macros"_s, m.capturedStart(1), m.capturedStart(2), u"{{"_s);
            if (const auto r = rest.matchView(after); r.hasMatch()) {
                t.to = int(cursor + r.capturedLength(1));
                t.closing = r.captured(2);
            }
            return t;
        }
    }
    // [[pages / ![[embeds
    {
        static const QRegularExpression re(u"(!?)\\[\\[([^\\[\\]|\\n]*)$"_s);
        static const QRegularExpression rest(u"^([^\\[\\]|\\n]*)(\\]\\]|\\|)"_s);
        if (const auto m = re.matchView(before); m.hasMatch())
            return target(u"pages"_s, m, u"[["_s, rest);
    }
    // ((block refs
    {
        static const QRegularExpression re(u"(!?)\\(\\(([^()\\n]*)$"_s);
        static const QRegularExpression rest(u"^([^()\\n]*)(\\)\\))"_s);
        if (const auto m = re.matchView(before); m.hasMatch()) {
            const qsizetype open = m.capturedStart(0);
            const bool afterWord = open > 0 && text::isWordChar(before[open - 1]);
            if (!afterWord || !m.capturedView(2).isEmpty())
                return target(u"blocks"_s, m, u"(("_s, rest);
        }
    }
    // Natural-language dates after a date token.
    {
        static const QRegularExpression re = text::unicodeRegex(
                u"(📅|⏳|🛫|⏰!?)\\x{FE0F}?[ \\t]+([^\\n📅⏳🛫⏰✅❌➕🔁]*)$"_s);
        static const QRegularExpression canonical(u"^\\d{4}-\\d{2}-\\d{2}"_s);
        // A written date: what follows it on the line (a #tag, an @date, a /command) may still
        // complete.
        if (const auto m = re.matchView(before); m.hasMatch() && !canonical.matchView(m.capturedView(2)).hasMatch())
            return result(u"date"_s, m.capturedStart(2), m.capturedStart(2), m.captured(1));
    }
    // @date
    {
        static const QRegularExpression re = text::unicodeRegex(u"(?:^|[\\s(])@([^\\s@][^@\\n]*)?$"_s);
        const auto m = re.matchView(before);
        const qsizetype at = before.lastIndexOf(u'@');
        // `(@2026-10-15 09:00)` is a written reminder (obsidian-reminder syntax), no phrase being
        // typed: what follows it on the line (a /command, a #tag) completes as anywhere else.
        const auto writtenReminder = [&] {
            if (at < 1 || before[at - 1] != u'(')
                return false;
            const QList<markdown::Token> tokens = markdown::findTokens(before.sliced(at - 1));
            return !tokens.isEmpty() && tokens.first().kind == markdown::TokenKind::ReminderCompat
                   && tokens.first().from == 0;
        };
        if (m.hasMatch() && !writtenReminder())
            return result(u"date"_s, at, at + 1, u"@"_s);
    }
    // #tags
    {
        static const QRegularExpression re = text::unicodeRegex(u"(?:^|[\\s(])#([\\p{L}\\p{N}\\p{M}_\\-/]*)$"_s);
        static const QRegularExpression rest = text::unicodeRegex(u"^[\\p{L}\\p{N}\\p{M}_\\-/]*"_s);
        if (const auto m = re.matchView(before); m.hasMatch()) {
            const qsizetype hash = m.capturedStart(1) - 1;
            const bool atBlockStart = lineStart + hash == 0;
            if (!(atBlockStart && m.capturedLength(1) == 0)) {
                CompletionTrigger t = result(u"tags"_s, m.capturedStart(1), m.capturedStart(1), u"#"_s);
                t.to = int(cursor + rest.matchView(after).capturedLength(0));
                return t;
            }
        }
    }
    // /slash
    {
        static const QRegularExpression re = text::unicodeRegex(u"(?:^|\\s)/([\\p{L}\\p{N}\\p{M}]*)$"_s);
        if (const auto m = re.matchView(before); m.hasMatch())
            return result(u"slash"_s, m.capturedStart(1) - 1, m.capturedStart(1), u"/"_s);
    }
    return {};
}

VaultConfig vaultConfigFromMap(const QVariantMap &m)
{
    VaultConfig c;
    // Texts a key sets (also to ""), then those only a non-empty value sets.
    for (const auto &[key, field] :
         {std::pair{u"journalsFolder"_s, &c.journalsFolder}, std::pair{u"newPagesFolder"_s, &c.newPagesFolder},
          std::pair{u"weeklyFileFormat"_s, &c.weeklyFileFormat}, std::pair{u"weeklyTemplate"_s, &c.weeklyTemplate},
          std::pair{u"monthlyFileFormat"_s, &c.monthlyFileFormat},
          std::pair{u"monthlyTemplate"_s, &c.monthlyTemplate}}) {
        if (m.contains(key))
            *field = m.value(key).toString();
    }
    for (const auto &[key, field] : {std::pair{u"journalFileFormat"_s, &c.journalFileFormat},
                                     std::pair{u"attachmentsFolder"_s, &c.attachmentsFolder},
                                     std::pair{u"templatesFolder"_s, &c.templatesFolder}}) {
        if (const QString value = m.value(key).toString(); !value.isEmpty())
            *field = value;
    }
    if (const QTime t = QTime::fromString(m.value(u"defaultReminderTime"_s).toString(), u"HH:mm"_s); t.isValid())
        c.defaultReminderTime = t;
    if (const int ws = m.value(u"weekStartsOn"_s).toInt(); ws >= 1 && ws <= 7)
        c.weekStartsOn = Qt::DayOfWeek(ws);
    if (const auto mode = markdown::parseNoteMode(m.value(u"journalMode"_s).toString()))
        c.journalMode = *mode;
    if (const auto mode = markdown::parseNoteMode(m.value(u"pageMode"_s).toString()))
        c.pageMode = *mode;
    // Weekly and monthly notes (periodic/periodic.h): their folders follow the journals folder.
    c.weeklyFolder = m.value(u"weeklyFolder"_s, c.journalsFolder).toString();
    c.monthlyFolder = m.value(u"monthlyFolder"_s, c.journalsFolder).toString();
    return c;
}

// ---------------------------------------------------------------------------------------------

const QString &SlashCommand::name(dates::UiLocale locale) const
{
    switch (locale) {
    case dates::UiLocale::Polish:
        return namePl;
    case dates::UiLocale::German:
        return nameDe;
    case dates::UiLocale::English:
        break;
    }
    return nameEn;
}

const QString &SlashCommand::syntax(dates::UiLocale locale) const
{
    switch (locale) {
    case dates::UiLocale::Polish:
        return syntaxPl;
    case dates::UiLocale::German:
        return syntaxDe;
    case dates::UiLocale::English:
        break;
    }
    return syntaxEn;
}

const QList<SlashCommand> &slashCommands()
{
    // A table: one command per entry (clang-format would put every field on its own line).
    // clang-format off
    static const QList<SlashCommand> commands{
            // The menu's order. A bare "/" lists every command (SuggestionModel caps no slash list):
            // its first screen (5 rows on touch, 8 on desktop) mixes the kinds used most — a phone's
            // five end with Reminder…, then Due date…, File…, Image… —, then come text blocks,
            // dates, inserts and data, and the other task statuses last. A filtered list
            // ranks by the match, then by this order, which keeps the statuses in the status menu's
            // order ("/zad"), Heading 1–3, Table before Table from CSV…, File… before Image…
            // ("/załącznik" is a file first) before the picture from the internet, Drawing before
            // Drawing on…. "task" is the plain "make it a task" of old.
            {u"task"_s, u"Zadanie: do zrobienia"_s, u"Task: to do"_s, u"Aufgabe: offen"_s, u"square-check-big"_s, u"[ ]"_s,
             u"- [ ] zadanie"_s, u"- [ ] task"_s, u"- [ ] Aufgabe"_s,
             {u"zadanie"_s, u"todo"_s, u"do zrobienia"_s, u"checkbox"_s, u"zrobić"_s, u"status"_s, u"aufgabe"_s}},
            {u"h1"_s, u"Nagłówek 1"_s, u"Heading 1"_s, u"Überschrift 1"_s, u"heading"_s, u"#"_s, u"# Nagłówek"_s, u"# Heading"_s, u"# Überschrift"_s,
             {u"tytuł"_s, u"title"_s, u"h1"_s, u"titel"_s}},
            {u"h2"_s, u"Nagłówek 2"_s, u"Heading 2"_s, u"Überschrift 2"_s, u"heading"_s, u"##"_s, u"## Nagłówek"_s, u"## Heading"_s, u"## Überschrift"_s,
             {u"h2"_s}},
            {u"table"_s, u"Tabela"_s, u"Table"_s, u"Tabelle"_s, u"table"_s, u"| |"_s,
             u"| kolumna | kolumna |"_s, u"| column | column |"_s, u"| Spalte | Spalte |"_s,
             {u"tabelka"_s, u"grid"_s, u"arkusz"_s, u"spreadsheet"_s, u"tabellenkalkulation"_s}},
            {u"reminder"_s, u"Przypomnienie…"_s, u"Reminder…"_s, u"Erinnerung…"_s, u"bell"_s, u"⏰"_s,
             u"⏰ data godzina"_s, u"⏰ date time"_s, u"⏰ Datum Uhrzeit"_s,
             {u"przypomnij"_s, u"powiadomienie"_s, u"remind"_s, u"notification"_s, u"erinnern"_s, u"benachrichtigung"_s}},
            {u"due"_s, u"Termin…"_s, u"Due date…"_s, u"Fälligkeitsdatum…"_s, u"calendar"_s, u"📅"_s, u"📅 data"_s, u"📅 date"_s, u"📅 Datum"_s,
             {u"deadline"_s, u"termin"_s, u"due"_s, u"frist"_s, u"fällig"_s}},
            {u"fileLink"_s, u"Plik…"_s, u"File…"_s, u"Datei…"_s, u"file"_s, u"[[…]]"_s, u"[[plik.docx]]"_s, u"[[file.docx]]"_s, u"[[datei.docx]]"_s,
             {u"załącznik"_s, u"dokument"_s, u"link do pliku"_s, u"attachment"_s, u"document"_s, u"link to a file"_s, u"anhang"_s, u"dokument"_s, u"link zu einer datei"_s}},
            {u"image"_s, u"Obraz…"_s, u"Image…"_s, u"Bild…"_s, u"image"_s, u"![[…]]"_s, u"![[obraz.png]]"_s, u"![[image.png]]"_s, u"![[bild.png]]"_s,
             {u"zdjęcie"_s, u"obrazek"_s, u"foto"_s, u"grafika"_s, u"załącznik"_s, u"plik"_s, u"picture"_s,
              u"photo"_s, u"attachment"_s, u"file"_s, u"foto"_s, u"grafik"_s, u"anhang"_s, u"datei"_s}},
            // Text blocks.
            {u"code"_s, u"Kod"_s, u"Code block"_s, u"Codeblock"_s, u"code"_s, u"```"_s, u"```język"_s, u"```language"_s, u"```sprache"_s,
             {u"snippet"_s, u"fence"_s, u"program"_s, u"quelltext"_s}},
            {u"quote"_s, u"Cytat"_s, u"Quote"_s, u"Zitat"_s, u"quote"_s, u">"_s, u"> cytat"_s, u"> quote"_s, u"> Zitat"_s, {u"blockquote"_s}},
            {u"callout"_s, u"Callout"_s, u"Callout"_s, u"Callout"_s, u"info"_s, u"> [!note]"_s,
             u"> [!note] tytuł"_s, u"> [!note] title"_s, u"> [!note] Titel"_s,
             {u"ramka"_s, u"notatka"_s, u"admonition"_s, u"note"_s, u"wskazówka"_s, u"tip"_s, u"hinweis"_s, u"kasten"_s, u"tipp"_s}},
            {u"h3"_s, u"Nagłówek 3"_s, u"Heading 3"_s, u"Überschrift 3"_s, u"heading"_s, u"###"_s, u"### Nagłówek"_s, u"### Heading"_s, u"### Überschrift"_s,
             {u"h3"_s}},
            {u"rule"_s, u"Linia pozioma"_s, u"Divider"_s, u"Trennlinie"_s, u"minus"_s, u"---"_s, u"---"_s, u"---"_s, u"---"_s,
             {u"separator"_s, u"linia"_s, u"hr"_s, u"rule"_s, u"linie"_s}},
            // Dates and priorities.
            {u"alarm"_s, u"Alarm…"_s, u"Alarm…"_s, u"Alarm…"_s, u"alarm-clock"_s, u"⏰!"_s, u"⏰! data godzina"_s, u"⏰! date time"_s, u"⏰! Datum Uhrzeit"_s,
             {u"budzik"_s, u"głośny"_s, u"wake"_s, u"wecker"_s}},
            {u"scheduled"_s, u"Zaplanuj…"_s, u"Scheduled…"_s, u"Geplant…"_s, u"hourglass"_s, u"⏳"_s, u"⏳ data"_s, u"⏳ date"_s, u"⏳ Datum"_s,
             {u"zaplanowane"_s, u"schedule"_s, u"plan"_s, u"planen"_s}},
            {u"recurrence"_s, u"Powtarzaj…"_s, u"Repeat…"_s, u"Wiederholen…"_s, u"repeat"_s, u"🔁"_s, u"🔁 co tydzień"_s, u"🔁 every week"_s, u"🔁 jede Woche"_s,
             {u"powtarzanie"_s, u"cykliczne"_s, u"co tydzień"_s, u"recurring"_s, u"every"_s, u"wiederholung"_s}},
            {u"today"_s, u"Dziś"_s, u"Today"_s, u"Heute"_s, u"calendar-check"_s, u"[[…]]"_s,
             u"[[dzisiejsza data]]"_s, u"[[today's date]]"_s, u"[[heutiges Datum]]"_s,
             {u"dzisiaj"_s, u"dziennik"_s, u"journal"_s}},
            {u"tomorrow"_s, u"Jutro"_s, u"Tomorrow"_s, u"Morgen"_s, u"calendar-plus"_s, u"[[…]]"_s,
             u"[[jutrzejsza data]]"_s, u"[[tomorrow's date]]"_s, u"[[morgiges Datum]]"_s,
             {u"jutro"_s}},
            {u"date"_s, u"Data…"_s, u"Date…"_s, u"Datum…"_s, u"calendar-days"_s, u"[[…]]"_s, u"[[data]]"_s, u"[[date]]"_s, u"[[Datum]]"_s,
             {u"kalendarz"_s, u"dzień"_s, u"calendar"_s, u"day"_s}},
            {u"time"_s, u"Aktualna godzina"_s, u"Current time"_s, u"Aktuelle Uhrzeit"_s, u"clock"_s, u"HH:mm"_s, u"GG:MM"_s, u"HH:MM"_s, u"HH:MM"_s,
             {u"godzina"_s, u"teraz"_s, u"now"_s, u"jetzt"_s, u"uhrzeit"_s}},
            {u"priorityHigh"_s, u"Priorytet wysoki"_s, u"High priority"_s, u"Hohe Priorität"_s, u"arrow-up"_s, u"⏫"_s,
             u"⏫ przy zadaniu"_s, u"⏫ on a task"_s, u"⏫ an einer Aufgabe"_s,
             {u"pilne"_s, u"ważne"_s, u"urgent"_s, u"priority"_s, u"wichtig"_s}},
            {u"priorityLow"_s, u"Priorytet niski"_s, u"Low priority"_s, u"Niedrige Priorität"_s, u"arrow-down"_s, u"🔽"_s,
             u"🔽 przy zadaniu"_s, u"🔽 on a task"_s, u"🔽 an einer Aufgabe"_s,
             {u"priority"_s}},
            // Inserts.
            {u"webImage"_s, u"Obraz z internetu…"_s, u"Picture from the internet…"_s, u"Bild aus dem Internet…"_s, u"image"_s, u"![](https://…)"_s,
             u"![](adres zdjęcia)"_s, u"![](picture address)"_s, u"![](Bildadresse)"_s,
             {u"zdjęcie"_s, u"obrazek"_s, u"internet"_s, u"sieć"_s, u"www"_s, u"adres"_s, u"url"_s, u"link"_s, u"web"_s,
              u"picture"_s, u"photo"_s, u"online"_s}},
            // A photo and a scan from the camera (docs/UI.md "Photo and scan"; a picture file where
            // there is no camera).
            {u"photo"_s, u"Zdjęcie"_s, u"Photo"_s, u"Foto"_s, u"camera"_s, u"![[….jpg]]"_s,
             u"zdjęcie z aparatu w notatce"_s, u"a photo from the camera in the note"_s, u"ein Foto der Kamera in der Notiz"_s,
             {u"aparat"_s, u"kamera"_s, u"fotka"_s, u"foto"_s, u"zrób zdjęcie"_s, u"camera"_s, u"picture"_s,
              u"snap"_s, u"take a photo"_s, u"kamera"_s}},
            {u"scan"_s, u"Skan dokumentu"_s, u"Scan document"_s, u"Dokument scannen"_s, u"scan-text"_s, u"![[….pdf]]"_s,
             u"strony z aparatu wyprostowane w PDF"_s, u"pages from the camera straightened into a PDF"_s, u"Seiten von der Kamera, gerade gerückt, als PDF"_s,
             {u"skanuj"_s, u"skaner"_s, u"dokument"_s, u"kartka"_s, u"paragon"_s, u"faktura"_s, u"pdf"_s,
              u"scanner"_s, u"document"_s, u"receipt"_s, u"invoice"_s, u"beleg"_s, u"quittung"_s}},
            {u"drawing"_s, u"Rysunek"_s, u"Drawing"_s, u"Zeichnung"_s, u"pen-tool"_s, u"![[….svg]]"_s,
             u"rysunek w notatce (SVG)"_s, u"drawing in the note (SVG)"_s, u"eine Zeichnung in der Notiz (SVG)"_s,
             {u"rysuj"_s, u"szkic"_s, u"notatka odręczna"_s, u"pismo odręczne"_s, u"pióro"_s, u"rysik"_s,
              u"draw"_s, u"sketch"_s, u"ink"_s, u"handwriting"_s, u"excalidraw"_s, u"pen"_s, u"zeichnen"_s, u"skizze"_s}},
            {u"voiceNote"_s, u"Notatka głosowa"_s, u"Voice note"_s, u"Sprachnotiz"_s, u"mic"_s, u"![[….m4a]]"_s,
             u"nagranie z mikrofonu, spisane na urządzeniu"_s, u"a recording from the microphone, transcribed on the device"_s, u"eine Aufnahme vom Mikrofon, auf dem Gerät transkribiert"_s,
             {u"nagranie"_s, u"nagraj"_s, u"mikrofon"_s, u"dyktuj"_s, u"dyktowanie"_s, u"głos"_s, u"dźwięk"_s,
              u"audio"_s, u"transkrypcja"_s, u"record"_s, u"recording"_s, u"microphone"_s, u"dictate"_s,
              u"voice"_s, u"sound"_s, u"transcribe"_s, u"memo"_s, u"aufnahme"_s, u"diktieren"_s, u"mikrofon"_s}},
            {u"drawingOn"_s, u"Rysunek na obrazie lub PDF…"_s, u"Drawing on a picture or PDF…"_s, u"Zeichnung auf einem Bild oder PDF…"_s, u"pen-tool"_s,
             u"![[… s. 1.svg]]"_s, u"notatki na slajdzie, stronie PDF, zdjęciu"_s,
             u"notes on a slide, a PDF page, a photo"_s, u"Notizen auf einer Folie, einer PDF-Seite, einem Foto"_s,
             {u"slajd"_s, u"slajdy"_s, u"pdf"_s, u"podkład"_s, u"wykład"_s, u"tło"_s, u"prezentacja"_s, u"slide"_s,
              u"annotate"_s, u"backdrop"_s, u"lecture"_s, u"folie"_s, u"vorlesung"_s}},
            {u"embed"_s, u"Osadź"_s, u"Embed"_s, u"Einbetten"_s, u"copy"_s, u"![[ ]]"_s, u"![[Strona]]"_s, u"![[Page]]"_s, u"![[Seite]]"_s,
             {u"osadź stronę"_s, u"sekcja"_s, u"transkluzja"_s, u"transclude"_s, u"section"_s, u"page"_s}},
            {u"blockRef"_s, u"Odwołanie do bloku"_s, u"Block reference"_s, u"Blockverweis"_s, u"link"_s, u"(( ))"_s,
             u"((id bloku))"_s, u"((block id))"_s, u"((Block-ID))"_s,
             {u"blok"_s, u"odwołanie"_s, u"reference"_s, u"ref"_s}},
            {u"template"_s, u"Szablon…"_s, u"Template…"_s, u"Vorlage…"_s, u"sparkles"_s, u"{{ }}"_s,
             u"z folderu szablonów"_s, u"from the templates folder"_s, u"aus dem Vorlagenordner"_s,
             {u"wzór"_s, u"szablony"_s}},
            {u"csvTable"_s, u"Tabela z CSV…"_s, u"Table from CSV…"_s, u"Tabelle aus CSV…"_s, u"table"_s, u"CSV"_s,
             u"tabela z pliku CSV (Excel, arkusz)"_s, u"table from a CSV file (Excel, spreadsheet)"_s, u"Tabelle aus einer CSV-Datei (Excel, Tabellenkalkulation)"_s,
             {u"csv"_s, u"import"_s, u"excel"_s, u"arkusz"_s, u"tabela"_s, u"spreadsheet"_s, u"table"_s}},
            // Encrypted text (docs/UI.md "Encrypted notes"): the dialog asks for it and a password.
            {u"encrypt"_s, u"Tekst zaszyfrowany…"_s, u"Encrypted text…"_s, u"Verschlüsselter Text…"_s, u"lock"_s, u"%%\U0001F510γ … \U0001F510%%"_s,
             u"pod hasłem, widoczny dopiero po odblokowaniu"_s, u"under a password, shown only once unlocked"_s, u"mit Passwort, erst nach dem Entsperren sichtbar"_s,
             {u"szyfr"_s, u"zaszyfruj"_s, u"hasło"_s, u"sekret"_s, u"tajne"_s, u"prywatne"_s, u"encrypt"_s, u"password"_s,
              u"secret"_s, u"private"_s, u"meld"_s, u"verschlüsseln"_s, u"passwort"_s, u"geheim"_s}},
            // Data.
            {u"calc"_s, u"Obliczenia"_s, u"Calculation"_s, u"Berechnung"_s, u"calculator"_s, u"```calc"_s,
             u"blok ```calc"_s, u"```calc block"_s, u"```calc-Block"_s,
             {u"kalkulator"_s, u"liczenie"_s, u"oblicz"_s, u"rechnen"_s}},
            {u"query"_s, u"Zapytanie"_s, u"Query"_s, u"Abfrage"_s, u"filter"_s, u"```query"_s,
             u"blok ```query"_s, u"```query block"_s, u"```query-Block"_s,
             {u"kwerenda"_s, u"wyszukaj"_s, u"lista zadań"_s, u"filtr"_s, u"search"_s}},
            {u"mermaid"_s, u"Diagram"_s, u"Diagram"_s, u"Diagramm"_s, u"network"_s, u"```mermaid"_s,
             u"blok ```mermaid: schemat, sekwencja, wykres kołowy"_s,
             u"```mermaid block: flowchart, sequence, pie chart"_s, u"```mermaid-Block: Ablaufdiagramm, Sequenz, Kreisdiagramm"_s,
             {u"mermaid"_s, u"schemat"_s, u"schemat blokowy"_s, u"graf"_s, u"wykres"_s, u"sekwencja"_s,
              u"flowchart"_s, u"graph"_s, u"chart"_s, u"sequence"_s, u"pie"_s, u"ablaufdiagramm"_s}},
            {u"chart"_s, u"Wykres"_s, u"Chart"_s, u"Tabellendiagramm"_s, u"chart-column"_s, u"```chart"_s,
             u"wykres z tabeli powyżej: słupkowy, liniowy, kołowy"_s,
             u"chart of the table above: bar, line, pie"_s, u"Diagramm der Tabelle darüber: Balken, Linie, Kreis"_s,
             {u"wykres"_s, u"diagram"_s, u"słupki"_s, u"słupkowy"_s, u"liniowy"_s, u"kołowy"_s, u"graph"_s,
              u"chart"_s, u"plot"_s, u"bar"_s, u"line"_s, u"pie"_s, u"balken"_s, u"kreisdiagramm"_s}},
            {u"math"_s, u"Wzór matematyczny"_s, u"Math formula"_s, u"Mathematische Formel"_s, u"sigma"_s, u"```math"_s,
             u"blok ```math (LaTeX)"_s, u"```math block (LaTeX)"_s, u"```math-Block (LaTeX)"_s,
             {u"wzór"_s, u"równanie"_s, u"latex"_s, u"formuła"_s, u"math"_s, u"matematyka"_s,
              u"formula"_s, u"equation"_s, u"tex"_s, u"formel"_s, u"gleichung"_s}},
            // The other task statuses (docs/SYNTAX.md §5), in the status menu's order. No "teraz" / "now"
            // (the current time's) and no "later" (Logseq's LATER is to do).
            {u"taskDoing"_s, u"Zadanie: w toku"_s, u"Task: in progress"_s, u"Aufgabe: in Arbeit"_s, u"clock"_s, u"[/]"_s,
             u"- [/] zadanie"_s, u"- [/] task"_s, u"- [/] Aufgabe"_s,
             {u"zadanie"_s, u"w toku"_s, u"doing"_s, u"status"_s}},
            {u"taskDone"_s, u"Zadanie: zrobione"_s, u"Task: done"_s, u"Aufgabe: erledigt"_s, u"circle-check"_s, u"[x]"_s,
             u"- [x] zadanie ✅ data"_s, u"- [x] task ✅ date"_s, u"- [x] Aufgabe ✅ Datum"_s,
             {u"zadanie"_s, u"zrobione"_s, u"gotowe"_s, u"ukończone"_s, u"done"_s, u"finished"_s, u"status"_s, u"fertig"_s}},
            {u"taskWaiting"_s, u"Zadanie: oczekujące"_s, u"Task: waiting"_s, u"Aufgabe: wartend"_s, u"hourglass"_s, u"[>]"_s,
             u"- [>] zadanie"_s, u"- [>] task"_s, u"- [>] Aufgabe"_s,
             {u"zadanie"_s, u"czeka"_s, u"odłożone"_s, u"waiting"_s, u"deferred"_s, u"status"_s, u"zurückgestellt"_s}},
            {u"taskCancelled"_s, u"Zadanie: anulowane"_s, u"Task: cancelled"_s, u"Aufgabe: abgebrochen"_s, u"circle-x"_s, u"[-]"_s,
             u"- [-] zadanie ❌ data"_s, u"- [-] task ❌ date"_s, u"- [-] Aufgabe ❌ Datum"_s,
             {u"zadanie"_s, u"anulowane"_s, u"porzucone"_s, u"cancel"_s, u"canceled"_s, u"status"_s, u"abgesagt"_s}},
            {u"taskNone"_s, u"Zadanie: bez statusu"_s, u"Task: no status"_s, u"Aufgabe: ohne Status"_s, u"list"_s, u"-"_s,
             u"- zadanie (bez pola wyboru)"_s, u"- task (no checkbox)"_s, u"- Aufgabe (ohne Kästchen)"_s,
             {u"zadanie"_s, u"bez statusu"_s, u"usuń status"_s, u"zwykły punkt"_s, u"remove status"_s,
              u"none"_s, u"status"_s, u"status entfernen"_s}},
    };
    // clang-format on
    return commands;
}

const SlashCommand *slashCommand(QStringView id)
{
    for (const SlashCommand &c : slashCommands()) {
        if (c.id == id)
            return &c;
    }
    return nullptr;
}

QStringList &unavailableSlashCommands()
{
    static QStringList ids;
    return ids;
}

void setUnavailableSlashCommands(const QStringList &ids)
{
    unavailableSlashCommands() = ids;
}

namespace {
// How a name or keyword matches the folded query `q` (folded): 0 at its start, 1 at a word's
// start, 2 anywhere, NoMatch not at all; with no query everything matches.
constexpr int NoMatch = 100;
int foldedRank(const QString &q, QStringView name)
{
    if (q.isEmpty())
        return 0;
    const QString f = text::foldKey(name);
    if (f.startsWith(q))
        return 0;
    if (f.contains(u' ' + q) || f.contains(u'-' + q))
        return 1;
    return f.contains(q) ? 2 : NoMatch;
}
int commandRank(const SlashCommand &c, const QString &q)
{
    int best = std::min({foldedRank(q, c.namePl), foldedRank(q, c.nameEn), foldedRank(q, c.nameDe),
                         foldedRank(q, c.id)});
    for (const QString &k : c.keywords)
        best = std::min(best, foldedRank(q, k) + 3);
    return best;
}
} // namespace

int slashMatchRank(QStringView name, QStringView filter)
{
    const int r = foldedRank(text::foldKey(filter).trimmed(), name);
    return r >= NoMatch ? -1 : r;
}

int slashCommandRank(const SlashCommand &c, QStringView filter)
{
    const int r = commandRank(c, text::foldKey(filter).trimmed());
    return r >= NoMatch ? -1 : r;
}

QList<const SlashCommand *> filterSlashCommands(QStringView filter)
{
    const QString q = text::foldKey(filter).trimmed();
    // Names before keywords, then the menu's order.
    QList<std::pair<int, const SlashCommand *>> ranked;
    int order = 0;
    for (const SlashCommand &c : slashCommands()) {
        ++order;
        if (unavailableSlashCommands().contains(c.id))
            continue;
        const int best = commandRank(c, q);
        if (best < NoMatch)
            ranked.append({best * 1000 + order, &c});
    }
    std::ranges::stable_sort(ranked, [](const auto &a, const auto &b) { return a.first < b.first; });
    QList<const SlashCommand *> out;
    out.reserve(ranked.size());
    for (const auto &r : std::as_const(ranked))
        out.append(r.second);
    return out;
}

QString slashTemplate(QStringView id, dates::UiLocale locale, int *cursor)
{
    const bool polish = locale == dates::UiLocale::Polish;
    QString text;
    int c = 0;
    if (id == u"table") {
        const QString a = polish ? u"Kolumna 1"_s : u"Column 1"_s;
        const QString b = polish ? u"Kolumna 2"_s : u"Column 2"_s;
        text = u"| "_s + a + u" | "_s + b + u" |\n| --- | --- |\n|  |  |"_s;
        c = 2;
    } else if (id == u"calc") {
        text = u"```calc\n\n```"_s;
        c = 8;
    } else if (id == u"math") {
        text = u"```math\n\n```"_s;
        c = 8;
    } else if (id == u"mermaid") {
        const QString first = u"```mermaid\nflowchart TD\n    A["_s + (polish ? u"Początek"_s : u"Start"_s);
        text = first + u"] --> B["_s + (polish ? u"Koniec"_s : u"End"_s) + u"]\n```"_s;
        c = int(text.size() - 4);
    } else if (id == u"chart") {
        text = polish ? u"```chart\ntyp: słupkowy\ntabela: powyżej\n```"_s
                      : u"```chart\ntype: bar\ntable: above\n```"_s;
        c = int(text.size() - 4);
    } else if (id == u"query") {
        text = u"```query\ntype:tasks status:open\n```"_s;
        c = 9;
    } else if (id == u"code") {
        text = u"```\n\n```"_s;
        c = 4;
    } else if (id == u"rule") {
        text = u"---"_s;
        c = 3;
    }
    if (cursor)
        *cursor = c;
    return text;
}

// ---------------------------------------------------------------------------------------------

namespace {

/// Lengths of the common prefix and (non-overlapping) common suffix of two texts.
std::pair<qsizetype, qsizetype> commonEnds(QStringView a, QStringView b)
{
    const qsizetype max = std::min(a.size(), b.size());
    qsizetype p = 0;
    while (p < max && a[p] == b[p])
        ++p;
    qsizetype s = 0;
    while (s < max - p && a[a.size() - 1 - s] == b[b.size() - 1 - s])
        ++s;
    return {p, s};
}

} // namespace

int snapToCharacter(QStringView text, int pos)
{
    pos = std::clamp(pos, 0, int(text.size()));
    if (pos > 0 && pos < text.size() && text[pos].isLowSurrogate() && text[pos - 1].isHighSurrogate())
        ++pos;
    return pos;
}

QString restoreLineEndings(const QString &original, const QString &edited, const QString &eol)
{
    // `original` as a TextEdit shows it, and where each of its characters comes from.
    QString shown;
    shown.reserve(original.size());
    QList<qsizetype> source;
    source.reserve(original.size() + 1);
    for (qsizetype i = 0; i < original.size(); ++i) {
        source.append(i);
        if (original[i] == u'\r') {
            shown.append(u'\n');
            if (i + 1 < original.size() && original[i + 1] == u'\n')
                ++i;
        } else {
            shown.append(original[i]);
        }
    }
    source.append(original.size());
    if (shown == edited)
        return original;
    const auto [p, s] = commonEnds(shown, edited);
    QString middle = edited.mid(p, edited.size() - p - s);
    if (eol != u"\n") {
        // Bare line feeds only (an `edited` with its own "\r\n" keeps them).
        QString out;
        out.reserve(middle.size() + middle.size() / 16);
        for (qsizetype i = 0; i < middle.size(); ++i) {
            if (middle[i] == u'\n' && (p + i == 0 || edited[p + i - 1] != u'\r'))
                out += eol;
            else
                out += middle[i];
        }
        middle = out;
    }
    return original.left(source[p]) + middle + original.mid(source[shown.size() - s]);
}

namespace {

/// A place in a text with its own line endings and the same place as a TextEdit shows it.
struct ShownWalk {
    qsizetype index = 0; ///< in the text
    qsizetype shown = 0; ///< as shown (every "\r\n" and lone "\r" one "\n")
};

/// Moves `walk` forward to the shown position `target`, from one "\r" to the next: between them
/// both count alike (a text without "\r" before the target: one search of what lies before it).
/// False when `target` is past the end.
bool walkTo(QStringView text, ShownWalk &walk, qsizetype target)
{
    while (walk.shown < target) {
        // Searched no further than the target could be (a "\r" past it changes nothing).
        const qsizetype reach = std::min(text.size(), walk.index + (target - walk.shown));
        const qsizetype found = text.sliced(walk.index, reach - walk.index).indexOf(u'\r');
        const qsizetype cr = found < 0 ? -1 : walk.index + found;
        if (cr < 0 && reach - walk.index == target - walk.shown) {
            walk.index = reach;
            walk.shown = target;
            return true;
        }
        const qsizetype stop = cr < 0 ? text.size() : cr;
        walk.shown += stop - walk.index;
        walk.index = stop;
        if (cr < 0)
            return false;
        walk.index += walk.index + 1 < text.size() && text[walk.index + 1] == u'\n' ? 2 : 1;
        ++walk.shown;
    }
    return true;
}

} // namespace

std::optional<SourceEdit> sourceEditOf(QStringView original, qsizetype from, qsizetype removed, QStringView inserted,
                                       QStringView eol)
{
    if (from < 0 || removed < 0)
        return std::nullopt;
    ShownWalk walk;
    if (!walkTo(original, walk, from))
        return std::nullopt;
    const ShownWalk start = walk;
    if (!walkTo(original, walk, from + removed))
        return std::nullopt;
    // The range reported may be wider than what changed (several edits of one undo step, formats
    // only): only what differs is replaced, so the line terminators around it keep their bytes.
    const QString was = shownText(original.sliced(start.index, walk.index - start.index).toString());
    if (was == inserted)
        return SourceEdit{start.index, 0, {}};
    const auto [p, s] = commonEnds(was, inserted);
    walk = start;
    walkTo(original, walk, from + p);
    const qsizetype first = walk.index;
    walkTo(original, walk, from + removed - s);
    SourceEdit edit{first, walk.index - first, {}};
    const QStringView middle = inserted.sliced(p, inserted.size() - p - s);
    if (eol == u"\n" || !middle.contains(u'\n')) {
        edit.inserted = middle.toString();
    } else {
        // Bare line feeds only (an `inserted` with its own "\r\n" keeps them).
        edit.inserted.reserve(middle.size() + middle.size() / 16);
        for (qsizetype k = 0; k < middle.size(); ++k) {
            if (middle[k] == u'\n' && (p + k == 0 || inserted[p + k - 1] != u'\r'))
                edit.inserted += eol;
            else
                edit.inserted += middle[k];
        }
    }
    // "\r" right before "\n" would be one line break where the TextEdit shows two: a lone "\r"
    // before the edit, or an inserted one (eol "\r") before the text after it, becomes "\r\n".
    const qsizetype end = edit.from + edit.removed;
    const QChar next = !edit.inserted.isEmpty() ? edit.inserted.front()
                       : end < original.size()  ? original[end]
                                                : QChar();
    if (edit.from > 0 && original[edit.from - 1] == u'\r' && next == u'\n') {
        --edit.from;
        ++edit.removed;
        edit.inserted.prepend(u"\r\n"_s);
    }
    if (edit.inserted.endsWith(u'\r') && end < original.size() && original[end] == u'\n')
        edit.inserted += u'\n';
    return edit;
}

QString shownText(const QString &text)
{
    if (!text.contains(u'\r'))
        return text;
    QString shown = text;
    return shown.replace(u"\r\n"_s, u"\n"_s).replace(u'\r', u'\n');
}

TextDelta TextDelta::between(const QString &before, const QString &after)
{
    const auto [p, s] = commonEnds(before, after);
    TextDelta d;
    d.from = p;
    d.removed = before.mid(p, before.size() - p - s);
    d.inserted = after.mid(p, after.size() - p - s);
    return d;
}

QStringList tableCellLines(const QString &cell)
{
    if (!cell.contains(u"<br", Qt::CaseInsensitive))
        return {cell};
    static const QRegularExpression br(u"<br\\s*/?>"_s, QRegularExpression::CaseInsensitiveOption);
    return cell.split(br);
}

} // namespace brulion::editor
