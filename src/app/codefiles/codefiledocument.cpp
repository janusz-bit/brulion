#include "codefiledocument.h"

#include "codefilesbackground_p.h"

#include "codefiles/search.h"
#include "codefiles/viewer.h"
#include "io/clipboardhtml.h"
#include "io/htmlmarkdown.h"

#include <QCryptographicHash>
#include <QDir>
#include <QLocale>
#include <QSaveFile>
#include <QRegularExpression>
#include <QSet>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::codefiles {

struct CodeFileDocument::Loaded {
    QString path;
    QString kind;
    bool truncated = false;
    qint64 size = 0;
    QString language;
    int maxColumns = 0;
    QStringList lines;
    QList<QList<CodeSpan>> spans;
    TextShape shape;
    QByteArray hash;
    bool archive = false;
};

namespace {

constexpr CodeToken AllTokens[] = {CodeToken::Keyword,  CodeToken::Type,         CodeToken::Constant,
                                   CodeToken::Builtin,  CodeToken::Function,     CodeToken::Number,
                                   CodeToken::String,   CodeToken::Comment,      CodeToken::Preprocessor,
                                   CodeToken::Tag,      CodeToken::Attribute,    CodeToken::Property,
                                   CodeToken::Variable, CodeToken::Inserted,     CodeToken::Deleted};

QString kindName(FileKind kind)
{
    switch (kind) {
    case FileKind::Text: return u"text"_s;
    case FileKind::Picture: return u"picture"_s;
    case FileKind::Binary: return u"binary"_s;
    case FileKind::Missing: return u"missing"_s;
    case FileKind::Folder: return u"folder"_s;
    case FileKind::Unreadable: return u"unreadable"_s;
    }
    return {};
}

int columnsOf(QStringView line, int tabWidth)
{
    int columns = 0;
    for (const QChar c : line.first(std::min<qsizetype>(line.size(), CodeFileDocument::MaxLineLength)))
        columns = c == u'\t' ? (columns / tabWidth + 1) * tabWidth : columns + 1;
    return columns;
}

/// `text` as shown from column `*column` on: tabs to the next stop of `tabWidth`, control
/// characters as nothing (the replacement character as itself).
QString shownText(QStringView text, int tabWidth, int *column)
{
    QString out;
    out.reserve(text.size());
    for (const QChar c : text) {
        if (c == u'\t') {
            const int to = (*column / tabWidth + 1) * tabWidth;
            out += QString(to - *column, u' ');
            *column = to;
            continue;
        }
        if (c.unicode() >= 0x20 || c.unicode() == 0x1b)
            out += c;
        ++*column;
    }
    return out;
}

/// Shown text as StyledText.
void appendEscaped(QString &out, QStringView text)
{
    for (const QChar c : text) {
        switch (c.unicode()) {
        // (StyledText folds runs of spaces into one.)
        case u' ': out += u"&nbsp;"_s; break;
        case u'<': out += u"&lt;"_s; break;
        case u'>': out += u"&gt;"_s; break;
        case u'&': out += u"&amp;"_s; break;
        case u'"': out += u"&quot;"_s; break;
        default: out += c;
        }
    }
}

} // namespace

CodeFileDocument::CodeFileDocument(QObject *parent) : QAbstractListModel(parent) { }

int CodeFileDocument::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_lines.size());
}

QHash<int, QByteArray> CodeFileDocument::roleNames() const
{
    return {{NumberRole, "number"}, {HtmlRole, "html"}, {TextRole, "text"}, {SegmentsRole, "segments"}};
}

QVariant CodeFileDocument::data(const QModelIndex &index, int role) const
{
    const int row = index.row();
    if (!index.isValid() || row < 0 || row >= int(m_lines.size()))
        return {};
    switch (role) {
    case NumberRole: return row + 1;
    case TextRole: return m_lines.at(row);
    case HtmlRole: return segmentsHtml(segmentsOf(row));
    case SegmentsRole: {
        QVariantList out;
        for (const LineSegment &s : segmentsOf(row))
            out.append(QVariantMap{{u"text"_s, s.text}, {u"colour"_s, s.colour}, {u"matched"_s, s.matched}});
        return out;
    }
    default: return {};
    }
}

namespace {

/// The colour of `spans` at `at` ("" none).
QString colourAt(const QList<CodeSpan> &spans, const QHash<int, QString> &colours, qsizetype at)
{
    for (const CodeSpan &s : spans)
        if (at >= s.from && at < s.from + s.length)
            return colours.value(int(s.kind));
    return {};
}

bool matchedAt(const QList<std::pair<int, int>> &matches, qsizetype at)
{
    return std::ranges::any_of(matches, [at](const auto &m) { return at >= m.first && at < m.first + m.second; });
}

/// Where a line of `size` characters changes colour or match: its ends and every span's and match's.
QList<qsizetype> segmentEdges(qsizetype size, const QList<CodeSpan> &spans, const QList<std::pair<int, int>> &matches)
{
    QList<qsizetype> edges{0, size};
    for (const CodeSpan &s : spans)
        edges << s.from << s.from + s.length;
    for (const auto &[from, length] : matches)
        edges << from << from + length;
    std::ranges::sort(edges);
    edges.erase(std::unique(edges.begin(), edges.end()), edges.end());
    edges.removeIf([size](qsizetype e) { return e < 0 || e > size; });
    return edges;
}

} // namespace

QList<CodeFileDocument::LineSegment> CodeFileDocument::lineSegments(QStringView line, const QList<CodeSpan> &spans,
                                                                    const QHash<int, QString> &colours, int tabWidth,
                                                                    const QList<std::pair<int, int>> &matches,
                                                                    const QString &matchColour)
{
    tabWidth = std::max(1, tabWidth);
    const QStringView shown = line.first(std::min<qsizetype>(line.size(), MaxLineLength));
    QList<LineSegment> out;
    int column = 0;
    const QList<qsizetype> edges = segmentEdges(shown.size(), spans, matches);
    for (qsizetype i = 0; i + 1 < edges.size(); ++i) {
        const qsizetype from = edges.at(i);
        const bool matched = matchedAt(matches, from);
        const QString colour = matched && !matchColour.isEmpty() ? matchColour : colourAt(spans, colours, from);
        out.append({shownText(shown.sliced(from, edges.at(i + 1) - from), tabWidth, &column), colour, matched});
    }
    if (shown.size() < line.size())
        out.append({u"…"_s, QString(), false});
    return out;
}

QString CodeFileDocument::lineHtml(QStringView line, const QList<CodeSpan> &spans, const QHash<int, QString> &colours,
                                   int tabWidth, const QList<std::pair<int, int>> &matches, const QString &matchColour)
{
    return segmentsHtml(lineSegments(line, spans, colours, tabWidth, matches, matchColour));
}

QList<CodeFileDocument::LineSegment> CodeFileDocument::segmentsOf(int row) const
{
    return lineSegments(m_lines.at(row), m_spans.value(row), m_colours, m_tabWidth,
                        m_matches.isEmpty() ? QList<std::pair<int, int>>() : matchesOf(row),
                        m_palette.value(u"match"_s).toString());
}

QString CodeFileDocument::segmentsHtml(const QList<LineSegment> &segments)
{
    QString out;
    for (const LineSegment &s : segments) {
        if (s.matched)
            out += u"<b>"_s;
        if (!s.colour.isEmpty())
            out += u"<font color=\""_s + s.colour + u"\">"_s;
        appendEscaped(out, s.text);
        if (!s.colour.isEmpty())
            out += u"</font>"_s;
        if (s.matched)
            out += u"</b>"_s;
    }
    return out;
}

void CodeFileDocument::find(const QString &pattern, bool caseSensitive, bool wholeWord, bool regex)
{
    m_findPattern = pattern;
    m_findCase = caseSensitive;
    m_findWord = wholeWord;
    m_findRegex = regex;
    refind();
}

QList<CodeFileDocument::Match> CodeFileDocument::matchesIn(const QStringList &lines, const SearchOptions &options,
                                                           QString *error)
{
    const QRegularExpression expression = searchExpression(options);
    if (!expression.isValid()) {
        *error = expression.errorString();
        return {};
    }
    QList<Match> out;
    for (int row = 0; row < lines.size() && out.size() < MaxMatches; ++row)
        // (matchRanges() gives {start, end}.)
        for (const auto &[from, end] : matchRanges(lines.at(row), expression, MaxMatches))
            out.append({row, from, end - from});
    return out;
}

void CodeFileDocument::refind()
{
    const QList<Match> before = std::exchange(m_matches, {});
    m_findError.clear();
    if (!m_findPattern.isEmpty())
        m_matches = matchesIn(m_lines, {m_findPattern, m_findCase, m_findWord, m_findRegex}, &m_findError);
    // (The rows that had or have a match show it, or no longer.)
    QSet<int> rows;
    for (const Match &m : before + m_matches)
        rows.insert(m.row);
    for (const int row : std::as_const(rows))
        if (row < m_lines.size())
            Q_EMIT dataChanged(index(row), index(row), {HtmlRole, SegmentsRole});
    Q_EMIT findChanged();
}

QList<std::pair<int, int>> CodeFileDocument::matchesOf(int row) const
{
    // (In order of rows: those of `row` found by halves.)
    QList<std::pair<int, int>> out;
    auto it = std::lower_bound(m_matches.cbegin(), m_matches.cend(), row,
                               [](const Match &m, int r) { return m.row < r; });
    for (; it != m_matches.cend() && it->row == row; ++it)
        out.append({it->from, it->length});
    return out;
}

int CodeFileDocument::matchLine(int index) const
{
    return index >= 0 && index < m_matches.size() ? m_matches.at(index).row + 1 : 0;
}

int CodeFileDocument::nextMatch(int index, int delta) const
{
    const int n = int(m_matches.size());
    if (n == 0)
        return -1;
    if (index < 0)
        return delta < 0 ? n - 1 : 0;
    return ((index + (delta < 0 ? -1 : 1)) % n + n) % n;
}

void CodeFileDocument::setFolder(const QString &folder)
{
    if (folder == m_folder)
        return;
    m_folder = folder;
    Q_EMIT folderChanged();
    Q_EMIT pathChanged();
    load();
}

void CodeFileDocument::setPath(const QString &path)
{
    if (path == m_path)
        return;
    m_path = path;
    Q_EMIT pathChanged();
    load();
}

void CodeFileDocument::setPalette(const QVariantMap &palette)
{
    m_palette = palette;
    m_colours.clear();
    for (const CodeToken t : AllTokens) {
        const QVariant v = palette.value(codeTokenName(t));
        if (!v.isValid())
            continue;
        const QColor c = v.value<QColor>();
        const QColor colour = c.isValid() ? c : QColor::fromString(v.toString());
        if (colour.isValid())
            m_colours.insert(int(t), colour.name(colour.alpha() < 255 ? QColor::HexArgb : QColor::HexRgb));
    }
    Q_EMIT paletteChanged();
    if (!m_lines.isEmpty())
        Q_EMIT dataChanged(index(0), index(int(m_lines.size()) - 1), {HtmlRole, SegmentsRole});
}

void CodeFileDocument::setTabWidth(int width)
{
    width = std::clamp(width, 1, 16);
    if (width == m_tabWidth)
        return;
    m_tabWidth = width;
    Q_EMIT tabWidthChanged();
    load();
}

QString CodeFileDocument::absolutePath() const
{
    if (m_folder.isEmpty() || m_path.isEmpty())
        return {};
    const QString relative = relativeInside(m_folder, m_path);
    return relative.isEmpty() ? QString() : QDir::cleanPath(QDir(m_folder).absolutePath() + u'/' + relative);
}

QUrl CodeFileDocument::fileUrl() const
{
    const QString abs = absolutePath();
    return abs.isEmpty() ? QUrl() : QUrl::fromLocalFile(abs);
}

void CodeFileDocument::reload()
{
    load();
}

CodeFileDocument::Loaded CodeFileDocument::readFile(const QString &abs, int tabWidth)
{
    Loaded l;
    l.path = abs;
    const ViewerFile file = readForViewer(abs);
    l.kind = kindName(file.kind);
    l.truncated = file.truncated;
    l.size = file.size;
    l.shape = file.shape;
    l.hash = file.hash;
    if (file.kind == FileKind::Binary && io::isZip(io::fileHead(abs, 4))) {
        const io::ZipListing listing = io::listZipFile(abs, MaxArchiveLines);
        if (listing.ok) {
            // (A ZIP archive: its files listed as the lines, nothing to edit — no hash.)
            l.kind = u"text"_s;
            l.archive = true;
            l.hash.clear();
            lexLines(archiveLines(listing).join(u'\n'), tabWidth, l);
        }
        return l;
    }
    if (file.kind != FileKind::Text)
        return l;
    l.language = languageForPath(abs);
    QStringView text = file.text;
    // (A last line break ends the last line: no empty line after it.)
    if (text.endsWith(u'\n'))
        text.chop(text.endsWith(u"\r\n") ? 2 : 1);
    else if (text.endsWith(u'\r'))
        text.chop(1);
    lexLines(text, tabWidth, l);
    return l;
}

void CodeFileDocument::lexLines(QStringView text, int tabWidth, Loaded &l)
{
    CodeState state;
    qsizetype start = 0;
    const qsizetype n = text.size();
    while (start <= n) {
        qsizetype end = start;
        while (end < n && text.at(end) != u'\n' && text.at(end) != u'\r')
            ++end;
        const QStringView line = text.sliced(start, end - start);
        l.lines.append(line.toString());
        l.spans.append(lexCodeLine(l.language, line, &state));
        l.maxColumns = std::max(l.maxColumns, columnsOf(line, tabWidth));
        if (end >= n)
            break;
        start = end + ((text.at(end) == u'\r' && end + 1 < n && text.at(end + 1) == u'\n') ? 2 : 1);
    }
}

void CodeFileDocument::load()
{
    const int generation = ++m_generation;
    if (m_folder.isEmpty() || m_path.isEmpty()) {
        apply({});
        return;
    }
    const QString abs = absolutePath();
    if (abs.isEmpty()) {
        Loaded refused;
        refused.kind = u"outside"_s;
        apply(refused);
        return;
    }
    // (The same file read again keeps its lines shown until the new ones are there.)
    if (m_kind != u"loading" && abs != m_loadedPath) {
        m_kind = u"loading"_s;
        Q_EMIT loaded();
    }
    const int tabWidth = m_tabWidth;
    detail::onPool<Loaded>(
            this,
            [abs, tabWidth] { return readFile(abs, tabWidth); },
            [this, generation](Loaded l) {
                if (generation == m_generation)
                    apply(std::move(l));
            });
}

void CodeFileDocument::apply(Loaded l)
{
    beginResetModel();
    m_loadedPath = l.path;
    m_kind = l.kind;
    m_truncated = l.truncated;
    m_size = l.size;
    m_language = l.language;
    m_maxColumns = l.maxColumns;
    m_lines = std::move(l.lines);
    m_spans = std::move(l.spans);
    m_shape = l.shape;
    m_hash = l.hash;
    m_archive = l.archive;
    m_matches.clear();
    endResetModel();
    Q_EMIT loaded();
    if (!m_findPattern.isEmpty())
        refind();
}

bool CodeFileDocument::editable() const
{
    return m_kind == u"text" && !m_truncated && !m_shape.lossy && !m_hash.isEmpty() && !pdf();
}

QStringList CodeFileDocument::archiveLines(const io::ZipListing &listing)
{
    QStringList out;
    for (const io::ZipListEntry &e : listing.entries) {
        const QString size = QLocale::c().formattedDataSize(e.size, 1, QLocale::DataSizeTraditionalFormat);
        out << size.rightJustified(10) + u"  "_s + e.path + (e.encrypted ? tr(" (encrypted)") : QString());
    }
    if (listing.cut)
        out << tr("… and more files (%n listed)", "", int(listing.entries.size()));
    return out;
}

bool CodeFileDocument::pdf() const
{
    // (Binary, or text-like — a PDF may be all ASCII —: its pages either way.)
    return (m_kind == u"binary" || m_kind == u"text")
           && QFileInfo(m_path).suffix().compare(u"pdf"_s, Qt::CaseInsensitive) == 0;
}

bool CodeFileDocument::renderable() const
{
    const QString suffix = QFileInfo(m_path).suffix().toLower();
    return m_kind == u"text" && !m_archive
           && (suffix == u"md" || suffix == u"markdown" || suffix == u"html" || suffix == u"htm");
}

QString CodeFileDocument::renderedHtml() const
{
    if (!renderable())
        return {};
    const QString text = m_lines.join(u'\n');
    // (An HTML file through Markdown: its text, headings, lists, tables and links; its scripts, styles,
    // handlers and pictures never reach the view — nothing of it runs or is loaded.)
    const QString suffix = QFileInfo(m_path).suffix().toLower();
    return renderMarkdown(suffix.startsWith(u"htm") ? io::htmlToMarkdown(text).markdown : text);
}

QString CodeFileDocument::renderMarkdown(const QString &markdown)
{
    return io::clipboardHtml(markdown);
}

QString CodeFileDocument::editText() const
{
    return editable() ? m_lines.join(u'\n') + (m_shape.finalNewline ? u"\n"_s : QString()) : QString();
}

QString CodeFileDocument::save(const QString &text)
{
    if (!editable())
        return tr("This file cannot be edited here.");
    const QString abs = absolutePath();
    QFile current(abs);
    if (!current.open(QIODevice::ReadOnly)
        || QCryptographicHash::hash(current.readAll(), QCryptographicHash::Sha1) != m_hash)
        return tr("The file changed on disk since it was opened: reload it, then edit it again.");
    current.close();
    QSaveFile out(abs);
    const QByteArray bytes = encodeEdited(text, m_shape);
    if (!out.open(QIODevice::WriteOnly) || out.write(bytes) != bytes.size() || !out.commit())
        return tr("The file could not be saved: %1").arg(out.errorString());
    m_hash = QCryptographicHash::hash(bytes, QCryptographicHash::Sha1);
    load();
    return {};
}

QString CodeFileDocument::linesText(int from, int to) const
{
    if (m_lines.isEmpty())
        return {};
    if (to < from)
        std::swap(from, to);
    from = std::clamp(from, 1, int(m_lines.size()));
    to = std::clamp(to, 1, int(m_lines.size()));
    return m_lines.mid(from - 1, to - from + 1).join(u'\n');
}

QString CodeFileDocument::lineText(int line) const
{
    return line >= 1 && line <= int(m_lines.size()) ? m_lines.at(line - 1) : QString();
}

} // namespace brulion::codefiles
