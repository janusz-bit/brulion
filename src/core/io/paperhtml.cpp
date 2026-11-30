#include "io/paperhtml_p.h"

#include "io/exporters_p.h"
#include "io/htmlrender_p.h"
#include "io/messages_p.h"
#include "io/picturefile_p.h"

#include <QRegularExpression>

#include <algorithm>
#include <cmath>
#include <concepts>
#include <optional>
#include <utility>

namespace brulion::io::detail {

using namespace Qt::StringLiterals;

namespace {

/// The character an HTML entity names (`entity`: what is between '&' and ';'); "" for one we do
/// not know.
QString entityText(QStringView entity)
{
    static constexpr std::pair<QStringView, QStringView> Named[] = {
            {u"amp", u"&"}, {u"lt", u"<"}, {u"gt", u">"}, {u"quot", u"\""}, {u"apos", u"'"}};
    for (const auto &[name, character] : Named) {
        if (entity == name)
            return character.toString();
    }
    if (!entity.startsWith(u'#'))
        return {};
    bool ok = false;
    const bool hex = entity.startsWith(u"#x") || entity.startsWith(u"#X");
    const char32_t code = hex ? entity.sliced(2).toUInt(&ok, 16) : entity.sliced(1).toUInt(&ok, 10);
    if (!ok || code == 0 || code > QChar::LastValidCodePoint || QChar::isSurrogate(code))
        return {};
    return QString::fromUcs4(&code, 1);
}

/// The text of escaped HTML (what HtmlRenderer::escape produced, plus numeric references).
QString unescape(QStringView html)
{
    QString out;
    out.reserve(html.size());
    for (qsizetype i = 0; i < html.size(); ++i) {
        // An entity: '&', at most nine characters, ';'.
        const qsizetype end = html[i] == u'&' ? html.first(std::min(html.size(), i + 11)).indexOf(u';', i) : -1;
        const QString text = end < 0 ? QString() : entityText(html.sliced(i + 1, end - i - 1));
        if (text.isEmpty()) {
            out += html[i];
        } else {
            out += text;
            i = end;
        }
    }
    return out;
}

QString esc(const QString &text)
{
    return HtmlRenderer::escape(text);
}

/// The value of attribute `name` of a tag of ours (`name="…"`, escaped), unescaped; "" if none.
QString attribute(QStringView tag, QStringView name)
{
    const QString key = u' ' + name.toString() + u"=\""_s;
    const qsizetype at = tag.indexOf(key);
    if (at < 0)
        return {};
    const qsizetype from = at + key.size();
    const qsizetype to = tag.indexOf(u'"', from);
    return to < 0 ? QString() : unescape(tag.sliced(from, to - from));
}

bool isExternalLink(const QString &href)
{
    return href.startsWith(u"http://", Qt::CaseInsensitive) || href.startsWith(u"https://", Qt::CaseInsensitive)
           || href.startsWith(u"mailto:", Qt::CaseInsensitive);
}

/// `text` with the matches of `re` (never empty ones) replaced by what `replace` makes of them;
/// std::nullopt keeps a match as it is.
template<std::invocable<const QRegularExpressionMatch &> Replace>
QString replaceMatches(const QString &text, const QRegularExpression &re, Replace replace)
{
    QString out;
    qsizetype pos = 0;
    for (auto it = re.globalMatch(text); it.hasNext();) {
        const QRegularExpressionMatch m = it.next();
        const std::optional<QString> replacement = replace(m);
        if (!replacement)
            continue;
        out += QStringView(text).sliced(pos, m.capturedStart() - pos);
        out += *replacement;
        pos = m.capturedEnd();
    }
    if (pos == 0)
        return text;
    out += QStringView(text).sliced(pos);
    return out;
}

/// What paper shows of a table of our renderer.
struct TableRows {
    QStringView kept; ///< the table up to the first row left out (all of it when none is)
    int keptRows = 0;
    int allRows = 0;
};

/// The rows of `table` (our renderer's, from after `<table …>` to `</table>`) cut to at most
/// MaxTableRows rows and MaxTableCells cells.
TableRows limitTable(QStringView table)
{
    QList<qsizetype> rowStarts;
    for (qsizetype i = table.indexOf(u"<tr"); i >= 0; i = table.indexOf(u"<tr", i + 3)) {
        if (i + 3 < table.size() && (table[i + 3] == u'>' || table[i + 3] == u' '))
            rowStarts.append(i);
    }
    const int all = int(rowStarts.size());
    // Columns: the widest of the first rows (a row is one line of cells).
    qsizetype columns = 1;
    for (qsizetype r = 0; r < std::min(all, 3); ++r) {
        const qsizetype end = r + 1 < all ? rowStarts.at(r + 1) : table.size();
        const QStringView row = table.sliced(rowStarts.at(r), end - rowStarts.at(r));
        columns = std::max(columns, row.count(u"<td") + row.count(u"<th"));
    }
    const int rows = int(std::clamp<qsizetype>(PaperHtml::MaxTableCells / columns, 2, PaperHtml::MaxTableRows));
    if (all <= rows)
        return {table, all, all};
    return {table.first(rowStarts.at(rows)), rows, all};
}

/// The words of a date / reminder / priority chip of the HTML ("📅 2026-10-20" -> "due:
/// 2026-10-20"); "" to keep it as it is.
QString chipWords(const QString &classes, const QString &text)
{
    if (classes.startsWith(u"priority")) {
        const QString level = classes.section(u"priority-"_s, 1, 1).section(u' ', 0, 0);
        const QString name = level == u"highest"  ? IoMessages::tr("highest")
                             : level == u"high"   ? IoMessages::tr("high")
                             : level == u"medium" ? IoMessages::tr("medium")
                             : level == u"low"    ? IoMessages::tr("low")
                             : level == u"lowest" ? IoMessages::tr("lowest")
                                                  : QString();
        return name.isEmpty() ? QString() : IoMessages::tr("priority: %1").arg(name);
    }
    // A reminder's own recurrence follows it: "⏰ 2026-10-16 09:00 🔁 every week".
    const QString recurrenceMark = u" 🔁 "_s;
    QString main = text;
    QString repeats;
    if (const qsizetype at = text.indexOf(recurrenceMark); at > 0) {
        main = text.left(at);
        repeats = IoMessages::tr("repeats: %1").arg(text.sliced(at + recurrenceMark.size()).trimmed());
    }
    const auto after = [&](QStringView mark) { return main.sliced(mark.size()).trimmed(); };
    QString words;
    if (main.startsWith(u"📅"))
        words = IoMessages::tr("due: %1").arg(after(u"📅"));
    else if (main.startsWith(u"⏳"))
        words = IoMessages::tr("scheduled: %1").arg(after(u"⏳"));
    else if (main.startsWith(u"🛫"))
        words = IoMessages::tr("starts: %1").arg(after(u"🛫"));
    else if (main.startsWith(u"✅"))
        words = IoMessages::tr("done: %1").arg(after(u"✅"));
    else if (main.startsWith(u"❌"))
        words = IoMessages::tr("cancelled: %1").arg(after(u"❌"));
    else if (main.startsWith(u"🔁"))
        words = IoMessages::tr("repeats: %1").arg(after(u"🔁"));
    else if (main.startsWith(u"⏰!"))
        words = IoMessages::tr("alarm: %1").arg(after(u"⏰!"));
    else if (main.startsWith(u"⏰"))
        words = IoMessages::tr("reminder: %1").arg(after(u"⏰"));
    if (words.isEmpty())
        return {};
    return repeats.isEmpty() ? words : words + u", "_s + repeats;
}

} // namespace

PaperHtml::PaperHtml(const ExportInput &input, QSizeF textArea, const PicturePreparer &prepare)
    : m_textArea(textArea), m_prepare(prepare)
{
    const ExportResult r = makeHtmlSingleExporter()->run(input);
    m_warnings = r.warnings;
    QString page = r.files.isEmpty() ? QString() : QString::fromUtf8(r.files.first().data);
    const qsizetype from = page.indexOf(u"<main>");
    const qsizetype to = page.lastIndexOf(u"</main>");
    QString body = from >= 0 && to > from ? page.sliced(from + 6, to - from - 6) : QString();
    page.clear();
    m_notes = int(body.count(u"<section class=\"note\""));
    const QString vaultName = input.vaultName.trimmed();
    m_title = vaultName.isEmpty() ? u"Brulion"_s : vaultName;
    if (m_notes == 1) {
        static const QRegularExpression title(u"<h1 class=\"title\">(.*?)</h1>"_s);
        if (const auto m = title.match(body); m.hasMatch())
            m_title = unescape(m.capturedView(1));
    }
    m_html = u"<html><body>"_s + adapt(std::move(body)) + u"</body></html>"_s;
}

QString PaperHtml::addPicture(const PreparedPicture &picture, const QString &alt, int orientation)
{
    // Shown at its own size in CSS pixels, at most the text's width and most of a page's height.
    QSizeF size = picture.size;
    const QSizeF room(m_textArea.width(), m_textArea.height() * 0.85);
    if (size.width() > room.width() || size.height() > room.height())
        size = size.scaled(room, Qt::KeepAspectRatio);
    const QString name = u"brulion-picture:"_s + QString::number(m_pictures.size() + 1);
    m_pictures.insert(name, Picture{picture.data, picture.format, size, alt, orientation});
    return u"<img src=\""_s + name + u"\" width=\""_s + QString::number(std::max(1, qRound(size.width())))
           + u"\" height=\""_s + QString::number(std::max(1, qRound(size.height()))) + u"\">"_s;
}

QString PaperHtml::svgPicture(const QString &svg, const QString &alt)
{
    const std::optional<PreparedPicture> p = m_prepare ? m_prepare(svg.toUtf8(), u"image/svg+xml") : std::nullopt;
    return p ? addPicture(*p, alt) : QString();
}

QString PaperHtml::pictureHtml(const QString &src, const QString &alt)
{
    if (src.startsWith(u"data:")) {
        const qsizetype comma = src.indexOf(u',');
        const QString header = src.sliced(5, std::max<qsizetype>(0, comma - 5));
        const QString mime = header.section(u';', 0, 0).toLower();
        if (comma > 0 && header.endsWith(u";base64") && mime.startsWith(u"image/")) {
            const QByteArray bytes = QByteArray::fromBase64(QStringView(src).sliced(comma + 1).toLatin1());
            // (The preparer decodes, scales, turns and re-encodes; an SVG it rasterizes.)
            if (m_prepare) {
                if (const std::optional<PreparedPicture> p = m_prepare(bytes, mime))
                    return addPicture(*p, alt);
            } else if (const std::optional<PictureFileInfo> file = readPictureFileInfo(bytes)) {
                // None: a PNG or a JPEG as it is, its size from its headers, turned by the writer.
                const QSize shown =
                        pictureTurn(file->orientation).sideways() ? file->pixels.transposed() : file->pixels;
                return addPicture(PreparedPicture{bytes, file->format, QSizeF(shown)}, alt, file->orientation);
            }
        }
        const QString what = alt.isEmpty() ? mime : alt;
        m_warnings.append(IoMessages::tr("The picture “%1” could not be shown in the document.").arg(what));
        return u"<span class=\"missing\">"_s + esc(IoMessages::tr("Picture: %1").arg(what)) + u"</span>"_s;
    }
    // A picture from the internet without a copy in the export: its address.
    const QString label = IoMessages::tr("Picture: %1").arg(alt.isEmpty() ? src : alt);
    if (isExternalLink(src))
        return u"<a href=\""_s + esc(src) + u"\">"_s + esc(label) + u"</a>"_s;
    return u"<span class=\"missing\">"_s + esc(label) + u"</span>"_s;
}

QString PaperHtml::adapt(QString body)
{
    using RE = QRegularExpression;
    using Match = QRegularExpressionMatch;
    // One note: no table of contents, no notebook heading.
    if (m_notes <= 1) {
        static const RE head(u"^\\s*<h1>.*?</h1>\\s*<nav class=\"toc\">.*?</nav>"_s, RE::DotMatchesEverythingOption);
        body.remove(head);
    }
    // A first heading that repeats the title: the title alone.
    static const RE repeated(
            u"(<h1 class=\"title\">(.*?)</h1>\\n(?:<p class=\"tags\">.*?</p>)?)<h1 id=\"[^\"]*\">(.*?)</h1>"_s);
    body = replaceMatches(body, repeated, [](const Match &m) -> std::optional<QString> {
        const QString title = unescape(m.capturedView(2)).trimmed();
        if (title.compare(unescape(m.capturedView(3)).trimmed(), Qt::CaseInsensitive) != 0)
            return std::nullopt;
        return m.captured(1);
    });
    // Each note after the first on a new page.
    static const RE noteHeading(u"<section class=\"note\".*?<h1 class=\"title\""_s, RE::DotMatchesEverythingOption);
    bool first = true;
    body = replaceMatches(body, noteHeading, [&first](const Match &m) -> std::optional<QString> {
        if (std::exchange(first, false))
            return std::nullopt;
        return m.captured(0) + u" style=\"page-break-before:always\""_s;
    });
    // Mermaid diagrams: the SVG as a picture, else the source.
    static const RE figure(u"<figure class=\"mermaid\"[^>]*>(<svg\\b.*?</svg>)\\s*<details><summary>.*?</summary>"
                           u"<pre><code class=\"language-mermaid\">(.*?)</code></pre></details></figure>"_s,
                           RE::DotMatchesEverythingOption);
    static const RE svgTitle(u"<title>(.*?)</title>"_s, RE::DotMatchesEverythingOption);
    body = replaceMatches(body, figure, [this](const Match &m) -> std::optional<QString> {
        const QString svg = m.captured(1);
        const Match t = svgTitle.match(svg);
        const QString alt = t.hasMatch() ? unescape(t.capturedView(1)) : IoMessages::tr("Diagram");
        const QString picture = svgPicture(svg, alt);
        if (!picture.isEmpty())
            return u"<p class=\"picture\" align=\"center\">"_s + picture + u"</p>"_s;
        m_warnings.append(IoMessages::tr("A diagram could not be drawn in the document – its source is "
                                         "shown instead."));
        return u"<pre>"_s + m.capturedView(2) + u"</pre>"_s;
    });
    // Other inline SVG (charts…).
    static const RE inlineSvg(u"<svg\\b.*?</svg>"_s, RE::DotMatchesEverythingOption);
    body = replaceMatches(body, inlineSvg, [this](const Match &m) -> std::optional<QString> {
        const QString picture = svgPicture(m.captured(0), IoMessages::tr("Picture"));
        if (picture.isEmpty())
            m_warnings.append(IoMessages::tr("A picture could not be shown in the document."));
        return picture;
    });
    // Pictures, audio and video.
    static const RE media(u"<img\\b[^>]*>|<(audio|video)\\b[^>]*></(?:audio|video)>"_s);
    body = replaceMatches(body, media, [this](const Match &m) -> std::optional<QString> {
        if (m.capturedLength(1) > 0) {
            const QString what =
                    m.capturedView(1) == u"audio" ? IoMessages::tr("[Audio recording]") : IoMessages::tr("[Video]");
            return u"<span class=\"missing\">"_s + esc(what) + u"</span>"_s;
        }
        const QString src = attribute(m.capturedView(0), u"src");
        if (src.startsWith(u"brulion-picture:"))
            return std::nullopt; // a diagram's, made above
        return pictureHtml(src, attribute(m.capturedView(0), u"alt"));
    });
    // Links: to the web and mail stay links; inside the document (#…), to embedded attachments
    // (data:) and anything else become text in the link colour.
    static const RE anchor(u"<a\\b[^>]*>|</a>"_s);
    QList<bool> open; // per <a> not closed yet: whether it stays a link
    body = replaceMatches(body, anchor, [&open](const Match &m) -> std::optional<QString> {
        if (m.capturedView(0) == u"</a>")
            return !open.isEmpty() && !open.takeLast() ? u"</span>"_s : u"</a>"_s;
        const QString href = attribute(m.capturedView(0), u"href");
        const bool keep = isExternalLink(href);
        open.append(keep);
        return keep ? u"<a href=\""_s + esc(href) + u"\">"_s : u"<span class=\"link\">"_s;
    });
    // Tables: borders; a huge one keeps its first rows.
    {
        const QStringView view(body);
        QString out;
        qsizetype pos = 0;
        for (qsizetype at = view.indexOf(u"<table"); at >= 0; at = view.indexOf(u"<table", pos)) {
            const qsizetype end = view.indexOf(u"</table>", at);
            if (end < 0)
                break;
            const qsizetype close = view.indexOf(u'>', at);
            const auto [rows, kept, all] = limitTable(view.sliced(close + 1, end + 8 - (close + 1)));
            out += view.sliced(pos, at - pos);
            out += u"<table border=\"1\" cellspacing=\"0\" cellpadding=\"4\" "
                   u"style=\"border-collapse:collapse; border-style:solid; border-color:#bdb6a6\""_s
                   + view.sliced(at + 6, close - at - 6) + u'>' + rows;
            if (kept < all) {
                out += u"</tbody></table><p class=\"missing\">"_s
                       + esc(IoMessages::tr("(%1 more rows are left out)").arg(all - kept)) + u"</p>"_s;
                m_warnings.append(
                        IoMessages::tr("A table is too large for paper: only its first %1 rows are shown.").arg(kept));
            }
            pos = end + 8;
        }
        if (pos > 0)
            body = out + view.sliced(pos);
    }
    // Dates, reminders and priorities in words (as the Pandoc export writes them): emoji fonts
    // are colour bitmaps that a PDF does not show.
    static const RE chip(u"<span class=\"chip ([^\"]*)\">([^<]*)</span>"_s);
    body = replaceMatches(body, chip, [](const Match &m) -> std::optional<QString> {
        const QString words = chipWords(m.captured(1), unescape(m.capturedView(2)));
        if (words.isEmpty())
            return std::nullopt;
        return u"<span class=\"chip "_s + m.capturedView(1) + u"\">"_s + esc(words) + u"</span>"_s;
    });
    body.replace(u"<input type=\"checkbox\" disabled checked> "_s, kCheckedMark);
    body.replace(u"<input type=\"checkbox\" disabled> "_s, kUncheckedMark);
    // A coloured highlight's CSS colour is #RRGGBBAA; QTextDocument would read eight digits as
    // Qt's #AARRGGBB (the red `#FF5582A6` became blue `#5582A6`): rgba() is the same in both.
    static const QRegularExpression colouredMark(u"<mark style=\"background: #([0-9A-Fa-f]{6})([0-9A-Fa-f]{2});\">"_s);
    body = replaceMatches(body, colouredMark, [](const Match &m) -> std::optional<QString> {
        const QStringView hex = m.capturedView(1);
        const auto channel = [hex](int k) { return hex.sliced(k * 2, 2).toInt(nullptr, 16); };
        const int alpha = m.captured(2).toInt(nullptr, 16);
        return u"<span style=\"background-color:rgba(%1,%2,%3,%4)\">"_s.arg(channel(0))
                .arg(channel(1))
                .arg(channel(2))
                .arg(QString::number(alpha / 255.0, 'f', 3)); // (rounded: Qt truncates alpha × 255)
    });
    body.replace(u"<mark>"_s, u"<span style=\"background-color:#f9e2a6\">"_s).replace(u"</mark>"_s, u"</span>"_s);
    body.replace(u"<del>"_s, u"<s>"_s).replace(u"</del>"_s, u"</s>"_s);
    return body;
}

} // namespace brulion::io::detail
