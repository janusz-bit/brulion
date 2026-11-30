#include "io/htmlmarkdown.h"

#include "io/htmldom.h"

#include "io/htmlmath_p.h"
#include "io/htmlutil_p.h"
#include "markdown/blockdocument.h"
#include "markdown/inline.h"
#include "markdown/math.h"
#include "markdown/properties.h"

#include <QBrush>
#include <QColor>
#include <QFont>
#include <QHash>
#include <QRegularExpression>
#include <QSet>
#include <QTextBlock>
#include <QTextDocument>
#include <QTextFrame>
#include <QTextList>
#include <QTextTable>
#include <QUrl>

#include <algorithm>

namespace brulion::io {

using namespace Qt::StringLiterals;

namespace {

// Private-use characters carrying information through QTextDocument.
constexpr char16_t UncheckedBox = 0xE000;
constexpr char16_t CheckedBox = 0xE001;
constexpr char16_t LangOpen = 0xE002;
constexpr char16_t LangClose = 0xE003;
/// First character of the number prefix that marks the list formats of the parts of a list
/// split by ListSplitter (followed by a nonce and the number of the split list).
constexpr char16_t ListPartMarker = 0xE004;
const QString ImageScheme = u"brulion-img:"_s;
/// Lists with more items are split before QTextDocument parses them (see splitLongLists()).
constexpr int MaxListItems = 50;
/// Right margin given to every <blockquote>; QTextDocument adds the margins of nested quotes.
constexpr int QuoteMargin = 37;

/// QTextDocument that never loads a resource (no local files, no network).
class SafeDocument : public QTextDocument {
protected:
    QVariant loadResource(int, const QUrl &) override { return {}; }
};

// --- pre-processing ----------------------------------------------------------------------------

QString decodeEntities(const QString &s)
{
    if (!s.contains(u'&'))
        return s;
    static const QRegularExpression re(u"&(#[0-9]{1,7}|#[xX][0-9a-fA-F]{1,6}|amp|lt|gt|quot|apos|nbsp);"_s);
    QString out;
    qsizetype last = 0;
    for (auto it = re.globalMatch(s); it.hasNext();) {
        const auto m = it.next();
        out += QStringView(s).sliced(last, m.capturedStart() - last);
        const QStringView e = m.capturedView(1);
        if (e.startsWith(u'#')) {
            const bool hex = e.size() > 1 && (e[1] == u'x' || e[1] == u'X');
            bool ok = false;
            const uint cp = e.sliced(hex ? 2 : 1).toUInt(&ok, hex ? 16 : 10);
            if (ok && cp > 0 && cp <= 0x10FFFF && (cp < 0xD800 || cp > 0xDFFF))
                out += QStringView(QChar::fromUcs4(cp));
        } else {
            static const QHash<QString, QString> named = {{u"amp"_s, u"&"_s},  {u"lt"_s, u"<"_s},
                                                          {u"gt"_s, u">"_s},   {u"quot"_s, u"\""_s},
                                                          {u"apos"_s, u"'"_s}, {u"nbsp"_s, u"\u00A0"_s}};
            out += named.value(e.toString());
        }
        last = m.capturedEnd();
    }
    out += QStringView(s).sliced(last);
    return out;
}

/// Value of an attribute in the attribute text of a tag (entities decoded; "" for a name without
/// value), or nullopt. Attributes are read in order, so a name inside another attribute's quoted
/// value (`alt="x src=y"`) is not taken for an attribute; the first occurrence wins, as in
/// browsers.
std::optional<QString> attribute(QStringView attrs, QStringView name)
{
    static const QRegularExpression re(u"([^\\s\"'>/=]+)(?:\\s*=\\s*(?:\"([^\"]*)\"|'([^']*)'|([^\\s\"'>]+)))?"_s);
    for (auto it = re.globalMatchView(attrs); it.hasNext();) {
        const auto m = it.next();
        if (m.capturedView(1).compare(name, Qt::CaseInsensitive) != 0)
            continue;
        for (int g = 2; g <= 4; ++g) {
            if (m.capturedLength(g) > 0)
                return decodeEntities(m.captured(g));
        }
        return QString();
    }
    return std::nullopt;
}

template<typename F>
QString replaceAll(const QString &s, const QRegularExpression &re, const F &replacement)
{
    QString out;
    qsizetype last = 0;
    for (auto it = re.globalMatch(s); it.hasNext();) {
        const auto m = it.next();
        out += QStringView(s).sliced(last, m.capturedStart() - last);
        out += replacement(m);
        last = m.capturedEnd();
    }
    if (last == 0)
        return s;
    out += QStringView(s).sliced(last);
    return out;
}

/// Is `c` part of a tag name (`<img`, `<my-element`)?
bool isTagNameChar(QChar c)
{
    return c.isLetterOrNumber() || c == u'-' || c == u':' || c == u'_';
}

/// Index of the '>' ending the tag whose attributes begin at `from`: quoted values may contain
/// '>'; a quote that is never closed ends at the first '>'. -1 when the tag never ends.
qsizetype startTagEnd(const QString &html, qsizetype from)
{
    QChar quote;
    for (qsizetype i = from; i < html.size(); ++i) {
        const QChar c = html[i];
        if (!quote.isNull()) {
            if (c == quote)
                quote = QChar();
        } else if (c == u'"' || c == u'\'') {
            quote = c;
        } else if (c == u'>') {
            return i;
        }
    }
    return quote.isNull() ? -1 : html.indexOf(u'>', from);
}

/// Replace every start tag `<name …>` / `<name …/>` by `fn(attributeText)`. Quoted attribute
/// values may contain '>' (`alt="a > b"`, inline SVG data URIs); a quote that is never closed
/// does not swallow the rest: the first '>' ends that tag, as for an unquoted value. Linear time
/// (no regular expression rescanning the document from every '<').
template<typename F>
QString replaceTags(const QString &html, QStringView name, const F &fn)
{
    QString out;
    qsizetype last = 0;
    qsizetype pos = 0;
    const QString open = u'<' + name.toString();
    while (pos < html.size()) {
        const qsizetype start = html.indexOf(open, pos, Qt::CaseInsensitive);
        if (start < 0)
            break;
        const qsizetype attrs = start + open.size();
        if (attrs < html.size() && isTagNameChar(html[attrs])) {
            pos = attrs; // "<imgx", not "<img"
            continue;
        }
        const qsizetype end = startTagEnd(html, attrs);
        if (end < 0)
            break; // no tag can end any more
        QStringView text = QStringView(html).sliced(attrs, end - attrs);
        if (text.endsWith(u'/'))
            text.chop(1);
        out += QStringView(html).sliced(last, start - last);
        out += fn(text);
        last = end + 1;
        pos = end + 1;
    }
    if (last == 0)
        return html;
    out += QStringView(html).sliced(last);
    return out;
}

struct Prepared {
    QString html;
    QList<HtmlImage> images;
    QList<detail::MathFormula> formulas; ///< what the math slots of `html` stand for
};

/// The address of the largest candidate of a `srcset` — by its width (`800w`), else its density
/// (`2x`) — or "". Parsed as the HTML standard does: a URL runs to whitespace (commas at its end
/// end the candidate), its descriptors to the next comma, so URLs with commas inside stay whole.
QString largestSrcsetCandidate(QStringView srcset)
{
    QString bestWidth;
    QString bestDensity;
    double width = -1;
    double density = -1;
    const qsizetype n = srcset.size();
    qsizetype i = 0;
    while (i < n) {
        while (i < n && (srcset.at(i).isSpace() || srcset.at(i) == u','))
            ++i;
        const qsizetype start = i;
        while (i < n && !srcset.at(i).isSpace())
            ++i;
        QStringView url = srcset.sliced(start, i - start);
        bool ended = false;
        while (url.endsWith(u',')) {
            url.chop(1);
            ended = true;
        }
        if (url.isEmpty())
            continue;
        double w = -1;
        double x = 1;
        if (!ended) {
            const qsizetype descriptors = i;
            while (i < n && srcset.at(i) != u',')
                ++i;
            const QStringView text = srcset.sliced(descriptors, i - descriptors).trimmed();
            for (const QStringView d : text.tokenize(u' ', Qt::SkipEmptyParts)) {
                bool ok = false;
                const double value = d.chopped(d.isEmpty() ? 0 : 1).toDouble(&ok);
                if (ok && d.endsWith(u'w'))
                    w = value;
                else if (ok && d.endsWith(u'x'))
                    x = value;
            }
        }
        if (w >= 0 && w > width) {
            width = w;
            bestWidth = url.toString();
        } else if (w < 0 && x > density) {
            density = x;
            bestDensity = url.toString();
        }
    }
    return bestWidth.isEmpty() ? bestDensity : bestWidth;
}

/// The picture an `<img>` shows: its `src`, or — when that is empty or a small data: placeholder of
/// a lazily loaded picture — what a script would put there (data-src, …), else the largest
/// `srcset` candidate.
QString pictureSource(QStringView attrs)
{
    QString src = attribute(attrs, u"src"_s).value_or(QString()).trimmed();
    if (!src.isEmpty() && !(src.startsWith(u"data:"_s, Qt::CaseInsensitive) && src.size() < 512))
        return src;
    for (const QStringView lazy :
         {u"data-src", u"data-lazy-src", u"data-original", u"data-actualsrc", u"data-hi-res-src", u"data-full-src"}) {
        const QString value = attribute(attrs, lazy).value_or(QString()).trimmed();
        if (!value.isEmpty() && !value.startsWith(u"data:"_s, Qt::CaseInsensitive))
            return value;
    }
    for (const QStringView set : {u"srcset", u"data-srcset", u"data-lazy-srcset"}) {
        const QString best = largestSrcsetCandidate(attribute(attrs, set).value_or(QString()));
        if (!best.isEmpty())
            return best;
    }
    return src;
}

/// The language of a code block named by the attributes of its `<pre>` or `<code>`: a class
/// `language-x` / `lang-x` / `highlight-source-x`, `data-lang`, `data-language`; "" when none.
QString codeLanguage(QStringView attrs)
{
    static const QRegularExpression language(u"(?:^|\\s)(?:language|lang|highlight-source)-([A-Za-z0-9_+#.-]+)"_s);
    static const QRegularExpression safe(u"^[A-Za-z0-9_+#.-]{1,40}$"_s);
    const auto m = language.match(attribute(attrs, u"class"_s).value_or(QString()));
    if (m.hasMatch())
        return m.captured(1);
    for (const QStringView name : {u"data-lang", u"data-language"}) {
        const QString value = attribute(attrs, name).value_or(QString()).trimmed();
        if (safe.match(value).hasMatch())
            return value;
    }
    return {};
}

QString htmlEscaped(const QString &text)
{
    return QString(text).toHtmlEscaped();
}

/// The address an embedded player is watched at: a YouTube or Vimeo player's page, a
/// protocol-relative address with https:; "" for anything but http(s) or a relative address.
QString embedAddress(const QString &raw)
{
    QString src = raw.trimmed();
    src.removeIf([](QChar c) { return c == u'\t' || c == u'\n' || c == u'\r'; });
    if (src.startsWith(u"//"))
        src.prepend(u"https:"_s);
    const QUrl url(src);
    const QString scheme = url.scheme().toLower();
    if (src.isEmpty() || (!scheme.isEmpty() && scheme != u"http" && scheme != u"https"))
        return {};
    static const QRegularExpression youtube(
            u"^https?://(?:www\\.)?youtube(?:-nocookie)?\\.com/embed/([A-Za-z0-9_-]{6,20})"_s,
            QRegularExpression::CaseInsensitiveOption);
    static const QRegularExpression vimeo(u"^https?://player\\.vimeo\\.com/video/(\\d{1,20})"_s,
                                          QRegularExpression::CaseInsensitiveOption);
    if (const auto m = youtube.match(src); m.hasMatch())
        return u"https://www.youtube.com/watch?v="_s + m.captured(1);
    if (const auto m = vimeo.match(src); m.hasMatch())
        return u"https://vimeo.com/"_s + m.captured(1);
    return src;
}

/// A paragraph linking to an embedded player ("" when it has no usable address).
QString embedLink(const QString &src, const QString &title)
{
    const QString address = embedAddress(src);
    if (address.isEmpty())
        return {};
    // Its title, else the file it plays ("zolw.mp4"), else the address.
    const QString file = QUrl(address).fileName();
    const QString label = !title.trimmed().isEmpty() ? title.simplified() : file.contains(u'.') ? file : address;
    return u"<p><a href=\""_s + htmlEscaped(address) + u"\">"_s + htmlEscaped(label) + u"</a></p>"_s;
}

/// `<iframe>`, `<video>` and `<audio>` with a source as links to it, in front of the element
/// (removeElements() then drops the element with its content).
QString embedsAsLinks(const QString &html)
{
    QString s = replaceTags(html, u"iframe", [](QStringView attrs) -> QString {
        const QString title = attribute(attrs, u"title"_s).value_or(QString());
        return embedLink(attribute(attrs, u"src"_s).value_or(QString()), title) + u"<iframe>"_s;
    });
    // A video's or a sound's address: its own src, else the first <source src> inside it.
    for (const QStringView tag : {u"video", u"audio"}) {
        QString out;
        qsizetype last = 0;
        bool changed = false;
        const QString open = u'<' + tag.toString();
        const QString close = u"</"_s + tag.toString();
        for (qsizetype at = s.indexOf(open, 0, Qt::CaseInsensitive); at >= 0;
             at = s.indexOf(open, at + 1, Qt::CaseInsensitive)) {
            const qsizetype attrs = at + open.size();
            if (attrs < s.size() && isTagNameChar(s.at(attrs)))
                continue;
            const qsizetype end = startTagEnd(s, attrs);
            if (end < 0)
                break;
            const QStringView attrText = QStringView(s).sliced(attrs, end - attrs);
            QString src = attribute(attrText, u"src"_s).value_or(QString());
            if (src.trimmed().isEmpty()) {
                const qsizetype stop = s.indexOf(close, end, Qt::CaseInsensitive);
                const QStringView inside = QStringView(s).sliced(end + 1, (stop < 0 ? s.size() : stop) - end - 1);
                const qsizetype source = inside.indexOf(u"<source", 0, Qt::CaseInsensitive);
                if (source >= 0) {
                    const qsizetype sourceEnd = inside.indexOf(u'>', source);
                    if (sourceEnd > source)
                        src = attribute(inside.sliced(source + 7, sourceEnd - source - 7), u"src"_s)
                                      .value_or(QString());
                }
            }
            const QString link = embedLink(src, attribute(attrText, u"title"_s).value_or(QString()));
            if (link.isEmpty())
                continue;
            out += QStringView(s).sliced(last, at - last);
            out += link;
            last = at;
            changed = true;
        }
        if (changed) {
            out += QStringView(s).sliced(last);
            s = std::move(out);
        }
    }
    return s;
}

Prepared prepare(const QString &html, const HtmlToMarkdownOptions &options)
{
    Prepared p;
    static const QRegularExpression markClose(u"</mark\\s*>"_s, QRegularExpression::CaseInsensitiveOption);
    static const QRegularExpression preCode(u"<pre\\b([^>]*)>\\s*<code\\b([^>]*)>"_s,
                                            QRegularExpression::CaseInsensitiveOption);
    static const QRegularExpression githubPre(
            u"<div\\b([^>]*\\bhighlight-source-[A-Za-z0-9_+#.-]+[^>]*)>\\s*<pre\\b[^>]*>"_s,
            QRegularExpression::CaseInsensitiveOption);
    static const QRegularExpression blockClose(
            u"</(?:article|section|header|footer|nav|aside|main|figure|details|address|hgroup|search)\\s*>"_s,
            QRegularExpression::CaseInsensitiveOption);
    static const QRegularExpression figcaptionClose(u"</figcaption\\s*>"_s, QRegularExpression::CaseInsensitiveOption);
    static const QRegularExpression summaryClose(u"</summary\\s*>"_s, QRegularExpression::CaseInsensitiveOption);

    QString s = html;
    // The marker characters must only ever come from us (icon fonts use private-use code points).
    static_assert(CheckedBox == UncheckedBox + 1 && LangOpen == UncheckedBox + 2 && LangClose == UncheckedBox + 3);
    s.removeIf([](QChar c) { return c.unicode() >= UncheckedBox && c.unicode() <= LangClose; });
    if (options.mathFormulas) {
        // The marks and slots must only ever come from us.
        s.removeIf([](QChar c) {
            return c.unicode() == detail::FormulaOpen || c.unicode() == detail::FormulaClose
                   || c.unicode() == detail::MathSlotOpen || c.unicode() == detail::MathSlotClose;
        });
        detail::MathExtracted math = detail::extractMath(s);
        s = std::move(math.html);
        p.formulas = std::move(math.formulas);
    }
    if (options.embedsAsLinks)
        s = embedsAsLinks(s);
    s = detail::removeElements(s, {u"script"_s, u"style"_s, u"noscript"_s, u"template"_s, u"iframe"_s, u"object"_s,
                                   u"embed"_s, u"svg"_s, u"math"_s, u"canvas"_s, u"video"_s, u"audio"_s});
    s = detail::limitNesting(s);
    for (const QStringView dropped : {u"link", u"meta", u"base", u"script", u"style", u"iframe", u"object", u"embed",
                                      u"source", u"track", u"param"})
        s = replaceTags(s, dropped, [](QStringView) { return QString(); });
    // HTML5's sections and groups are unknown to QTextDocument, which would run their texts
    // together: blocks. A figure's caption is a paragraph of its own, in italics.
    for (const QStringView block : {u"article", u"section", u"header", u"footer", u"nav", u"aside", u"main", u"figure",
                                    u"details", u"address", u"hgroup", u"search"})
        s = replaceTags(s, block, [](QStringView) { return u"<div>"_s; });
    s.replace(blockClose, u"</div>"_s);
    s = replaceTags(s, u"figcaption", [](QStringView) { return u"<p><em>"_s; });
    s.replace(figcaptionClose, u"</em></p>"_s);
    s = replaceTags(s, u"summary", [](QStringView) { return u"<p><b>"_s; });
    s.replace(summaryClose, u"</b></p>"_s);
    s = replaceTags(s, u"input", [](QStringView attrs) -> QString {
        if (attribute(attrs, u"type"_s).value_or(QString()).compare(u"checkbox"_s, Qt::CaseInsensitive) != 0)
            return QString();
        return QString(QChar(attribute(attrs, u"checked"_s) ? CheckedBox : UncheckedBox)) + u' ';
    });
    s = replaceTags(s, u"img", [&](QStringView attrs) -> QString {
        p.images.append(HtmlImage{pictureSource(attrs), attribute(attrs, u"alt"_s).value_or(QString()).trimmed()});
        return u"<img src=\""_s + ImageScheme + QString::number(p.images.size() - 1) + u"\">"_s;
    });
    // Quote levels are read back from the accumulated right margin (see quoteLevel()).
    const QString quoteTag = u"<blockquote style=\"margin-right:"_s + QString::number(QuoteMargin) + u"px\">"_s;
    s = replaceTags(s, u"blockquote", [&](QStringView) { return quoteTag; });
    s = replaceTags(s, u"mark", [](QStringView) { return u"<span style=\"background-color:#fff59d\">"_s; });
    s.replace(markClose, u"</span>"_s);
    // GitHub: <div class="highlight highlight-source-python"><pre>…
    s = replaceAll(s, githubPre, [](const QRegularExpressionMatch &m) -> QString {
        const QString lang = codeLanguage(m.capturedView(1));
        return u"<div><pre>"_s + (lang.isEmpty() ? QString() : QChar(LangOpen) + lang + QChar(LangClose));
    });
    s = replaceAll(s, preCode, [](const QRegularExpressionMatch &m) -> QString {
        QString lang = codeLanguage(m.capturedView(2));
        if (lang.isEmpty())
            lang = codeLanguage(m.capturedView(1));
        QString out = u"<pre><code>"_s;
        if (!lang.isEmpty())
            out += QChar(LangOpen) + lang + QChar(LangClose);
        return out;
    });
    // A <pre> without <code> that names its language itself.
    s = replaceTags(s, u"pre", [](QStringView attrs) -> QString {
        const QString lang = codeLanguage(attrs);
        return lang.isEmpty() ? u"<pre>"_s : u"<pre>"_s + QChar(LangOpen) + lang + QChar(LangClose);
    });
    p.html = std::move(s);
    return p;
}

// --- long lists --------------------------------------------------------------------------------
//
// QTextDocument (Qt 6.11) needs time quadratic in the number of items of one list: every item
// added marks all blocks of its list dirty (QTextBlockGroupPrivate::markBlocksDirty) and
// QTextList::itemNumber() is a linear search. Long lists are therefore split into consecutive
// lists before parsing. To split exactly where QTextDocument would see a new item of the same
// list, ListSplitter follows the tokenizer and the tree building of QTextHtmlParser (qtbase
// src/gui/text/qtexthtmlparser.cpp: parse(), parseTag(), parseCloseTag(), parseWord(),
// parseAttributes(), resolveParent()); CSS cannot change the structure there (displayMode comes
// only from the element table). Whatever it does not follow exactly makes it leave the HTML
// alone.

enum class Element : quint8 {
    Other,
    P,
    Li,
    Ul,
    Ol,
    Td,
    Th,
    Tr,
    Table,
    Thead,
    Tbody,
    Tfoot,
    Caption,
    Dd,
    Dt,
    Dl,
    Body,
    Head,
};

struct ElementInfo {
    Element element = Element::Other;
    bool block = false; ///< QTextHtmlElement::DisplayBlock
    bool none = false;  ///< QTextHtmlElement::DisplayNone
    bool empty = false; ///< QTextHtmlParserNode::mayNotHaveChildren()
};

/// QTextHtmlParser's element table (only what decides the structure).
ElementInfo elementInfo(const QString &name)
{
    using E = Element;
    static const QHash<QString, ElementInfo> table = {
            {u"p"_s, {E::P, true}},
            {u"li"_s, {E::Li, true}},
            {u"ul"_s, {E::Ul, true}},
            {u"ol"_s, {E::Ol, true}},
            {u"td"_s, {E::Td, true}},
            {u"th"_s, {E::Th, true}},
            {u"tr"_s, {E::Tr}},
            {u"table"_s, {E::Table}},
            {u"thead"_s, {E::Thead}},
            {u"tbody"_s, {E::Tbody}},
            {u"tfoot"_s, {E::Tfoot}},
            {u"caption"_s, {E::Caption, true}},
            {u"dd"_s, {E::Dd, true}},
            {u"dt"_s, {E::Dt, true}},
            {u"dl"_s, {E::Dl, true}},
            {u"body"_s, {E::Body, true}},
            {u"qt"_s, {E::Body, true}},
            {u"head"_s, {E::Head, false, true}},
            {u"blockquote"_s, {E::Other, true}},
            {u"center"_s, {E::Other, true}},
            {u"div"_s, {E::Other, true}},
            {u"h1"_s, {E::Other, true}},
            {u"h2"_s, {E::Other, true}},
            {u"h3"_s, {E::Other, true}},
            {u"h4"_s, {E::Other, true}},
            {u"h5"_s, {E::Other, true}},
            {u"h6"_s, {E::Other, true}},
            {u"pre"_s, {E::Other, true}},
            {u"hr"_s, {E::Other, true, false, true}},
            {u"img"_s, {E::Other, false, false, true}},
            {u"br"_s, {E::Other, false, false, true}},
            {u"meta"_s, {E::Other, false, true, true}},
            {u"link"_s, {E::Other, false, true}},
            {u"script"_s, {E::Other, false, true}},
            {u"style"_s, {E::Other, false, true}},
            {u"title"_s, {E::Other, false, true}},
    };
    return table.value(name);
}

/// QTextHtmlParserNode::allowedInContext()
bool allowedIn(Element element, Element parent)
{
    using E = Element;
    switch (element) {
    case E::Dd:
    case E::Dt: return parent == E::Dl;
    case E::Tr: return parent == E::Table || parent == E::Thead || parent == E::Tbody || parent == E::Tfoot;
    case E::Th:
    case E::Td: return parent == E::Tr;
    case E::Thead:
    case E::Tbody:
    case E::Tfoot:
    case E::Caption: return parent == E::Table;
    case E::Body: return parent != E::Head;
    default: return true;
    }
}

class ListSplitter {
public:
    explicit ListSplitter(const QString &html) : m_txt(html), m_len(html.size()) { }

    struct Result {
        QString html;
        int parts = 0;  ///< number of lists split
        QString prefix; ///< number prefix of the parts' list formats, followed by the list's number
    };

    /// The HTML with every list of more than `maxItems` items split.
    Result split(int maxItems)
    {
        Result r{m_txt, 0, {}};
        // <!--StartFragment-->: Qt parses only the fragment; qrichtext: every node keeps white space.
        if (maxItems < 1 || !mayHaveLongList(maxItems) || m_txt.contains(u"<!--StartFragment-->"_s)
            || m_txt.contains(u"qrichtext"_s, Qt::CaseInsensitive))
            return r;
        if (!scan())
            return r;
        struct Insert {
            qsizetype from;
            qsizetype to; ///< replaced range [from, to)
            QString text;
        };
        QList<Insert> inserts;
        // The nonce keeps a document from posing as a part of a split list (`-qt-list-number-prefix`
        // in its own style attributes); it is a hash of the document, so the result is reproducible.
        r.prefix = QChar(ListPartMarker) + QString::number(qHash(QStringView(m_txt), 0), 16) + u':';
        for (const List &l : std::as_const(m_lists)) {
            if (!l.clean || l.ownText || l.keepsWhiteSpace || l.items.size() <= maxItems)
                continue;
            const QString name = l.ordered ? u"ol"_s : u"ul"_s;
            const QStringView attrs = QStringView(m_txt).sliced(l.attrsStart, l.attrsEnd - l.attrsStart);
            const QString marker =
                    u" style=\"-qt-list-number-prefix:'"_s + r.prefix + QString::number(r.parts) + u"';"_s;
            ++r.parts;
            inserts.append(Insert{l.tagStart, l.tagEnd, u'<' + name + attrs + marker + u" margin-bottom:0px\">"_s});
            for (qsizetype i = maxItems; i < l.items.size(); i += maxItems) {
                const bool last = i + maxItems >= l.items.size();
                const qsizetype at = l.items[i];
                inserts.append(Insert{at, at,
                                      u"</"_s + name + u"><"_s + name + attrs + marker + u" margin-top:0px"_s
                                              + (last ? u"\">"_s : u"; margin-bottom:0px\">"_s)});
            }
        }
        if (inserts.isEmpty())
            return r;
        std::ranges::sort(inserts, {}, &Insert::from);
        QString out;
        qsizetype last = 0;
        for (const Insert &in : std::as_const(inserts)) {
            out += QStringView(m_txt).sliced(last, in.from - last);
            out += in.text;
            last = in.to;
        }
        out += QStringView(m_txt).sliced(last);
        r.html = std::move(out);
        return r;
    }

private:
    struct Open {
        QString name; ///< tag as QTextHtmlParser keeps it (lower case)
        Element element = Element::Other;
        bool block = false;
        bool none = false;
        bool pre = false; ///< white-space may be pre / pre-wrap (inherited)
        int list = -1;    ///< index into m_lists for <ul>/<ol>
    };
    struct List {
        bool ordered = false;
        bool clean = false;   ///< the start tag can be written again with more attributes
        bool ownText = false; ///< text right after the start tag: the list gets a block (with its margins)
        /// An element inside keeps white space (white-space: pre / pre-wrap): after it an empty
        /// block keeps QTextHtmlImporter's "preserve white space" state, which a new list resets.
        bool keepsWhiteSpace = false;
        qsizetype tagStart = 0;
        qsizetype attrsStart = 0;
        qsizetype attrsEnd = 0;
        qsizetype tagEnd = 0;
        QList<qsizetype> items; ///< offsets of the '<' of the <li> that are children of the list
    };

    /// Can any list have more than `maxItems` items? Counts "<li" (QTextHtmlParser allows
    /// spaces after '<'); cheap, so that ordinary documents are not scanned.
    bool mayHaveLongList(int maxItems) const
    {
        int count = 0;
        for (qsizetype i = m_txt.indexOf(u'<'); i >= 0; i = m_txt.indexOf(u'<', i + 1)) {
            qsizetype k = i + 1;
            while (k < m_len && m_txt[k].isSpace())
                ++k;
            if (k + 1 < m_len && (m_txt[k] == u'l' || m_txt[k] == u'L')
                && (m_txt[k + 1] == u'i' || m_txt[k + 1] == u'I') && ++count > maxItems)
                return true;
        }
        return false;
    }

    bool hasPrefix(QChar c, qsizetype lookahead = 0) const
    {
        return m_pos + lookahead < m_len && m_txt[m_pos + lookahead] == c;
    }

    void eatSpace()
    {
        while (m_pos < m_len && m_txt[m_pos].isSpace() && m_txt[m_pos] != QChar::ParagraphSeparator)
            ++m_pos;
    }

    /// QTextHtmlParser::parseWord(). Entities are not decoded (`entity` is set when the word has
    /// one); a decoded entity never ends a word there, so the word ends at the same place.
    QString parseWord(bool *entity)
    {
        QString word;
        if (hasPrefix(u'"')) {
            ++m_pos;
            while (m_pos < m_len) {
                const QChar c = m_txt[m_pos++];
                if (c == u'"')
                    break;
                *entity = *entity || c == u'&';
                word += c;
            }
        } else if (hasPrefix(u'\'')) {
            ++m_pos;
            while (m_pos < m_len) {
                const QChar c = m_txt[m_pos++];
                if (c == u'\'' && m_txt[m_pos - 2] != u'\\')
                    break;
                word += c;
            }
        } else {
            while (m_pos < m_len) {
                const QChar c = m_txt[m_pos++];
                if (c == u'>' || (c == u'/' && hasPrefix(u'>')) || c == u'<' || c == u'=' || c.isSpace()) {
                    --m_pos;
                    break;
                }
                *entity = *entity || c == u'&';
                word += c;
            }
        }
        return word;
    }

    /// QTextHtmlParser::parseAttributes(); true when a `style` attribute may set `white-space`
    /// (or an attribute name has an entity: it may be `style`).
    bool parseAttributes()
    {
        bool whiteSpace = false;
        while (m_pos < m_len) {
            eatSpace();
            if (hasPrefix(u'>') || hasPrefix(u'/'))
                break;
            bool keyEntity = false;
            const QString key = parseWord(&keyEntity);
            if (key.isEmpty())
                break;
            QString value;
            eatSpace();
            if (hasPrefix(u'=')) {
                ++m_pos;
                eatSpace();
                bool valueEntity = false;
                value = parseWord(&valueEntity);
            }
            if (keyEntity
                || (key.compare(u"style"_s, Qt::CaseInsensitive) == 0
                    && (value.contains(u"white-space"_s, Qt::CaseInsensitive)
                        || value.contains(u"whitespace"_s, Qt::CaseInsensitive) || value.contains(u'\\')
                        || value.contains(u'&'))))
                whiteSpace = true;
        }
        return whiteSpace;
    }

    /// Follow the document; false when the structure cannot be followed exactly.
    bool scan()
    {
        while (m_pos < m_len) {
            qsizetype lt = m_txt.indexOf(u'<', m_pos);
            if (lt < 0)
                lt = m_len;
            // Text goes to the node created last: a list's own text when nothing but comments
            // came after its start tag (QTextHtmlImporter then gives the list a block).
            if (m_textList >= 0 && !QStringView(m_txt).sliced(m_pos, lt - m_pos).trimmed().isEmpty())
                m_lists[m_textList].ownText = true;
            if (lt == m_len)
                break;
            m_pos = lt + 1;
            if (!parseTag(lt))
                return false;
        }
        return true;
    }

    bool parseTag(qsizetype lt)
    {
        eatSpace();
        if (hasPrefix(u'!')) {
            ++m_pos;
            if (hasPrefix(u'-') && hasPrefix(u'-', 1)) {
                m_pos += 2;
                const qsizetype end = m_txt.indexOf(u"-->"_s, m_pos);
                m_pos = end >= 0 ? end + 3 : m_len;
            } else {
                skipPast(u'>');
            }
            return true;
        }
        m_textList = -1; // a node is created (comments create none)
        bool entity = false;
        if (hasPrefix(u'/')) {
            ++m_pos;
            const QString name = parseWord(&entity).toLower().trimmed();
            skipPast(u'>');
            // A void element's end tag can close the element opened after it (parseCloseTag()
            // looks at the node created before the last one): not followed here.
            if (entity || name == u"br" || name == u"img" || name == u"hr" || name == u"meta")
                return false;
            if (name.isEmpty())
                return true;
            for (qsizetype i = qsizetype(m_open.size()) - 1; i >= 0; --i) {
                if (m_open[i].name == name) {
                    m_open.resize(i);
                    break;
                }
            }
            return true;
        }
        const QString name = parseWord(&entity).toLower();
        if (entity)
            return false; // `<u&#108;>` is a <ul> for QTextHtmlParser
        const qsizetype attrsStart = m_pos;
        const bool whiteSpaceStyle = m_pos < m_len && m_txt[m_pos].isSpace() && parseAttributes();
        const qsizetype attrsEnd = m_pos;
        bool closed = false;
        while (m_pos < m_len && m_txt[m_pos] != u'>') {
            closed = closed || m_txt[m_pos] == u'/';
            ++m_pos;
        }
        const bool ended = m_pos < m_len;
        ++m_pos;
        if (name.isEmpty())
            return true; // a node without a tag never becomes a parent
        const ElementInfo info = elementInfo(name);
        const qsizetype parent = resolveParent(info.element);
        if (info.element == Element::Li && parent >= 0 && m_open[parent].list >= 0)
            m_lists[m_open[parent].list].items.append(lt);
        m_open.resize(parent + 1);
        const bool parentNone = parent >= 0 && m_open[parent].none;
        // <pre> is white-space: pre; <br> is pre-wrap but always inserts a line separator.
        const bool pre = (parent >= 0 && m_open[parent].pre) || name == u"pre" || whiteSpaceStyle;
        if (pre) {
            // Innermost first: the lists around a marked list are marked already (linear time).
            for (auto o = m_open.crbegin(); o != m_open.crend(); ++o) {
                if (o->list >= 0 && std::exchange(m_lists[o->list].keepsWhiteSpace, true))
                    break;
            }
        }
        Open node{name, info.element, info.block && !parentNone, info.none || parentNone, pre, -1};
        if (info.empty || closed) // closed again at once
            return true;
        if (info.element == Element::Ul || info.element == Element::Ol) {
            static const QRegularExpression plainAttributes(
                    u"\\A(?:[ \\t\\n\\r\\f]+[A-Za-z_:][-A-Za-z0-9_:.]*(?:[ \\t\\n\\r\\f]*=[ \\t\\n\\r\\f]*"
                    u"(?:\"[^\"]*\"|'[^'\\\\]*'|[A-Za-z0-9_.:#%+,;-]+))?)*[ \\t\\n\\r\\f]*\\z"_s);
            List l;
            l.ordered = info.element == Element::Ol;
            l.keepsWhiteSpace = pre;
            l.tagStart = lt;
            l.attrsStart = attrsStart;
            l.attrsEnd = attrsEnd;
            l.tagEnd = m_pos;
            // Everything up to '>' must be attributes QTextHtmlParser reads to the end, so that
            // attributes appended to a copy of the tag are read too.
            l.clean = ended
                      && plainAttributes.matchView(QStringView(m_txt).sliced(attrsStart, m_pos - 1 - attrsStart))
                                 .hasMatch();
            node.list = int(m_lists.size());
            m_textList = node.list;
            m_lists.append(l);
        }
        m_open.push_back(std::move(node));
        return true;
    }

    void skipPast(QChar c)
    {
        while (m_pos < m_len) {
            if (m_txt[m_pos++] == c)
                break;
        }
    }

    /// QTextHtmlParser::resolveParent(): index in m_open of the parent of a new `element`
    /// (-1: the root); may insert the <table>/<tr> QTextHtmlParser adds for a lone <td>/<tr>.
    qsizetype resolveParent(Element element)
    {
        qsizetype p = qsizetype(m_open.size()) - 1;
        const auto hasAncestor = [&](Element e) {
            for (qsizetype n = p; n >= 0; --n) {
                if (m_open[n].element == e)
                    return true;
            }
            return false;
        };
        // The inserted nodes keep the default display (inline) of QTextHtmlParserNode (and are
        // taken to keep white space like their parent).
        const bool pre = p >= 0 && m_open[p].pre;
        if (element == Element::Td && !hasAncestor(Element::Tr)) {
            m_open.push_back(Open{.name = u"table"_s, .element = Element::Table, .pre = pre});
            m_open.push_back(Open{.name = u"tr"_s, .element = Element::Tr, .pre = pre});
            p += 2;
        }
        if (element == Element::Tr && !hasAncestor(Element::Table)) {
            m_open.push_back(Open{.name = u"table"_s, .element = Element::Table, .pre = pre});
            p += 1;
        }
        if (element == Element::P) {
            qsizetype n = p;
            while (n >= 0 && !m_open[n].block)
                --n;
            if (n >= 0 && m_open[n].element == Element::P)
                p = n;
        }
        if ((element == Element::P || element == Element::Li) && p >= 0 && m_open[p].element == element)
            --p;
        while (p >= 0 && !allowedIn(element, m_open[p].element))
            --p;
        return p;
    }

    const QString &m_txt;
    const qsizetype m_len;
    qsizetype m_pos = 0;
    std::vector<Open> m_open; ///< the open elements, outermost first (the root is not included)
    QList<List> m_lists;
    int m_textList = -1; ///< the list whose start tag was the last tag (comments aside)
};

/// Number of the first item of a list (`<ol start="5">`; 1 when not given).
qint64 listStart(const QTextListFormat &lf)
{
    return lf.hasProperty(QTextFormat::ListStart) ? lf.start() : 1;
}

/// Number of the first item of each part of a list that ListSplitter split (`split`): the parts
/// continue the numbering of the list as QTextDocument counts its items.
QHash<const QTextList *, qint64> listPartStarts(const QTextDocument &doc, const ListSplitter::Result &split)
{
    QHash<int, qint64> next; // split list -> number of its next item
    QHash<const QTextList *, qint64> starts;
    QSet<const QTextList *> seen;
    for (QTextBlock b = doc.begin(); b.isValid(); b = b.next()) {
        const QTextList *list = b.textList();
        if (!list || seen.contains(list))
            continue;
        seen.insert(list);
        const QTextListFormat lf = list->format();
        const QString prefix = lf.numberPrefix();
        if (!prefix.startsWith(split.prefix))
            continue;
        bool ok = false;
        const int id = QStringView(prefix).sliced(split.prefix.size()).toInt(&ok);
        if (!ok || id < 0 || id >= split.parts)
            continue;
        const qint64 start = next.value(id, listStart(lf));
        starts.insert(list, start);
        next.insert(id, start + list->count());
    }
    return starts;
}

// --- inline ------------------------------------------------------------------------------------

bool isMonospaceFamily(const QString &family)
{
    static const QStringList mono = {
            u"monospace"_s,       u"courier"_s,        u"courier new"_s,     u"consolas"_s,
            u"menlo"_s,           u"monaco"_s,         u"source code pro"_s, u"dejavu sans mono"_s,
            u"liberation mono"_s, u"lucida console"_s, u"fira code"_s,       u"fira mono"_s,
            u"jetbrains mono"_s,  u"sf mono"_s,        u"ubuntu mono"_s,     u"roboto mono"_s};
    return mono.contains(family.trimmed().toLower().remove(u'"').remove(u'\''));
}

struct Style {
    bool bold = false;
    bool italic = false;
    bool strike = false;
    bool code = false;
    bool highlight = false;
    QString href;

    bool operator==(const Style &) const = default;
};

Style styleOf(const QTextCharFormat &cf, bool boldImplied)
{
    Style s;
    s.bold = !boldImplied && cf.fontWeight() >= QFont::DemiBold;
    s.italic = cf.fontItalic();
    s.strike = cf.fontStrikeOut();
    s.code = cf.fontFixedPitch();
    if (!s.code) {
        const QStringList families = cf.fontFamilies().toStringList();
        s.code = std::ranges::any_of(families, isMonospaceFamily);
    }
    const QBrush bg = cf.background();
    if (bg.style() != Qt::NoBrush) {
        const QColor c = bg.color();
        s.highlight = c.alpha() > 0 && c != QColor(Qt::white);
    }
    if (cf.isAnchor())
        s.href = cf.anchorHref();
    return s;
}

struct Run {
    Style style;
    QString text;
    int image = -1; ///< index into the prepared images (text is then empty)
};

/// A link or image destination as written in Markdown. Tabs and line breaks are dropped (browsers
/// drop them too), so schemes are checked on the result: `java&#9;script:` is `javascript:`.
QString encodeDestination(const QString &href)
{
    QString out;
    for (const QChar c : href) {
        switch (c.unicode()) {
        case u' ': out += u"%20"; break;
        case u'(': out += u"%28"; break;
        case u')': out += u"%29"; break;
        case u'<': out += u"%3C"; break;
        case u'>': out += u"%3E"; break;
        case u'\n':
        case u'\r':
        case u'\t': break;
        default: out += c;
        }
    }
    return out;
}

QString codeSpan(const QString &text)
{
    const qsizetype run = detail::longestRun(text, u'`');
    if (run == 0)
        return u'`' + text + u'`';
    const QString ticks(run + 1, u'`');
    return ticks + u' ' + text + u' ' + ticks;
}

class InlineWriter {
public:
    InlineWriter(const QList<HtmlImage> &images, const HtmlToMarkdownOptions &options)
        : m_images(images), m_options(options)
    { }

    /// Markdown of a block's content; `taskState` receives a leading checkbox (removed).
    QString block(const QTextBlock &block, bool boldImplied, std::optional<bool> *taskState = nullptr) const
    {
        return write(collect(block, boldImplied), taskState);
    }

    /// Markdown of runs of text and images (a block's content, however it was read).
    QString write(QList<Run> runs, std::optional<bool> *taskState = nullptr) const
    {
        if (taskState)
            *taskState = takeCheckbox(runs);
        QString out;
        for (qsizetype i = 0; i < runs.size();) {
            const QString &href = runs[i].style.href;
            qsizetype j = i + 1;
            if (!href.isEmpty()) {
                while (j < runs.size() && runs[j].style.href == href)
                    ++j;
            }
            QString label;
            for (qsizetype k = i; k < j; ++k)
                appendCollapsed(label, render(runs[k], out.isEmpty() && label.isEmpty(), !href.isEmpty()));
            appendCollapsed(out, href.isEmpty() ? label : linkMarkdown(href, label));
            i = j;
        }
        return out;
    }

    /// Append without doubling a space where a dropped element (an image) left two.
    static void appendCollapsed(QString &out, const QString &piece)
    {
        if (piece.startsWith(u' ') && out.endsWith(u' '))
            out += QStringView(piece).sliced(1);
        else
            out += piece;
    }

    /// A QTextDocument block's runs.
    QList<Run> runs(const QTextBlock &block, bool boldImplied) const { return collect(block, boldImplied); }

private:
    QList<Run> collect(const QTextBlock &block, bool boldImplied) const
    {
        QList<Run> runs;
        for (auto it = block.begin(); !it.atEnd(); ++it) {
            const QTextFragment fragment = it.fragment();
            if (!fragment.isValid())
                continue;
            const QTextCharFormat cf = fragment.charFormat();
            const Style style = styleOf(cf, boldImplied);
            if (cf.isImageFormat()) {
                // Identical images side by side share a fragment: a run for each of its characters.
                const QString name = cf.toImageFormat().name();
                const int index =
                        name.startsWith(ImageScheme) ? QStringView(name).sliced(ImageScheme.size()).toInt() : -1;
                for (int k = 0; k < fragment.length(); ++k)
                    runs.append(Run{style, QString(), index});
                continue;
            }
            if (!runs.isEmpty() && runs.last().image < 0 && runs.last().style == style)
                runs.last().text += fragment.text();
            else
                runs.append(Run{style, fragment.text(), -1});
        }
        return runs;
    }

    static std::optional<bool> takeCheckbox(QList<Run> &runs)
    {
        for (Run &r : runs) {
            if (r.image >= 0)
                return std::nullopt;
            qsizetype i = 0;
            while (i < r.text.size() && r.text.at(i).isSpace())
                ++i;
            if (i == r.text.size())
                continue;
            const QChar c = r.text.at(i);
            if (c != QChar(UncheckedBox) && c != QChar(CheckedBox))
                return std::nullopt;
            qsizetype end = i + 1;
            while (end < r.text.size() && r.text.at(end) == u' ')
                ++end;
            r.text.remove(0, end);
            return c == QChar(CheckedBox);
        }
        return std::nullopt;
    }

    /// `linkLabel`: the run is part of a link's label (brackets escaped).
    QString render(const Run &run, bool atStart, bool linkLabel) const
    {
        if (run.image >= 0)
            return imageMarkdown(run.image);
        QString text = run.text;
        text.replace(QChar(UncheckedBox), u"[ ]"_s).replace(QChar(CheckedBox), u"[x]"_s).replace(QChar::Nbsp, u' ');
        const QStringList lines = text.split(QChar::LineSeparator);
        QStringList out;
        for (qsizetype k = 0; k < lines.size(); ++k)
            out.append(styled(run.style, lines[k], atStart || k > 0, linkLabel));
        return out.join(u'\n');
    }

    static QString styled(const Style &style, const QString &text, bool lineStart, bool linkLabel)
    {
        const QStringView trimmed = QStringView(text).trimmed();
        if (trimmed.isEmpty())
            return text.isEmpty() ? QString() : u" "_s;
        const qsizetype lead = text.indexOf(trimmed.front());
        const QString before = lead > 0 ? u" "_s : QString();
        const QString after = text.size() > lead + trimmed.size() ? u" "_s : QString();
        if (style.code)
            return before + codeSpan(trimmed.toString()) + after;
        QString open;
        QString close;
        if (style.bold) {
            open += u"**";
            close.prepend(u"**");
        }
        if (style.italic) {
            open += u'*';
            close.prepend(u'*');
        }
        if (style.strike) {
            open += u"~~";
            close.prepend(u"~~");
        }
        if (style.highlight) {
            open += u"==";
            close.prepend(u"==");
        }
        return before + open + escapeMarkdownText(trimmed, lineStart && before.isEmpty() && open.isEmpty(), linkLabel)
               + close + after;
    }

    QString imageMarkdown(int index) const
    {
        if (index < 0 || index >= m_images.size())
            return {};
        const HtmlImage &image = m_images[index];
        if (m_options.image)
            return m_options.image(image);
        const QString destination = encodeDestination(image.src);
        const QString scheme = QUrl(destination).scheme().toLower();
        if (image.src.isEmpty() || (!scheme.isEmpty() && scheme != u"http" && scheme != u"https"))
            return {};
        return u"!["_s + escapeMarkdownText(image.alt, false, true) + u"]("_s + destination + u')';
    }

    QString linkMarkdown(const QString &href, const QString &label) const
    {
        if (m_options.link) {
            if (auto custom = m_options.link(href, label))
                return *custom;
        }
        const QString trimmedHref = href.trimmed();
        const QString destination = encodeDestination(trimmedHref);
        const QString scheme = QUrl(destination).scheme().toLower();
        if (trimmedHref.isEmpty() || trimmedHref.startsWith(u'#') || scheme == u"javascript" || scheme == u"vbscript"
            || scheme == u"data" || scheme == u"file")
            return label;
        const QString plainLabel = QString(label).remove(u'\\');
        if (label.trimmed().isEmpty() || plainLabel == trimmedHref
            || (scheme == u"mailto" && u"mailto:"_s + plainLabel == trimmedHref)) {
            return scheme.isEmpty() ? label : u'<' + destination + u'>';
        }
        return u'[' + label + u"]("_s + destination + u')';
    }

    const QList<HtmlImage> &m_images;
    const HtmlToMarkdownOptions &m_options;
};

// --- blocks ------------------------------------------------------------------------------------

/// Blockquote nesting of a block: QTextDocument marks only the first block of a quote with
/// BlockQuoteLevel, but accumulates the margins of all enclosing quotes.
int quoteLevel(const QTextBlockFormat &bf)
{
    const qreal right = bf.rightMargin();
    if (right < QuoteMargin)
        return 0;
    const int level = qRound(right / QuoteMargin);
    return qAbs(right - level * QuoteMargin) < 0.5 ? std::min(level, 8) : 0;
}

enum class Kind { Paragraph, Heading, List, Code, Table, Rule, Blank };

struct OutBlock {
    Kind kind = Kind::Paragraph;
    QStringList lines = {};
    int quote = 0;
    bool tightTop = false;    ///< no top margin (a <div> line)
    bool tightBottom = false; ///< no bottom margin
    bool codeEnd = false;     ///< a code block's last line had a bottom margin
    QString lang = {};        ///< code blocks: language of the fence
};

/// The marker of a task list item.
QString taskMarker(bool checked)
{
    return checked ? u"- [x] "_s : u"- [ ] "_s;
}

class BlockWriter {
public:
    BlockWriter(const QList<HtmlImage> &images, const HtmlToMarkdownOptions &options,
                QHash<const QTextList *, qint64> listStarts = {})
        : m_inline(images, options), m_listStarts(std::move(listStarts))
    { }

    void frame(QTextFrame *frame)
    {
        for (auto it = frame->begin(); !it.atEnd(); ++it) {
            if (QTextFrame *child = it.currentFrame()) {
                if (auto *table = qobject_cast<QTextTable *>(child))
                    this->table(table);
                else
                    this->frame(child);
            } else if (it.currentBlock().isValid()) {
                block(it.currentBlock());
            }
        }
    }

    QString markdown() const
    {
        struct Line {
            QString text;
            bool code = false; ///< a line inside a code block: kept exactly as written
        };
        QList<Line> lines;
        const OutBlock *prev = nullptr;
        bool pendingBlank = false;
        for (const OutBlock &b : m_blocks) {
            if (b.kind == Kind::Blank) {
                pendingBlank = prev != nullptr;
                continue;
            }
            if (prev) {
                const bool tight = !pendingBlank
                                   && ((prev->kind == Kind::List && b.kind == Kind::List)
                                       || (prev->kind == Kind::Paragraph && b.kind == Kind::Paragraph
                                           && prev->tightBottom && b.tightTop && prev->quote == b.quote));
                if (!tight)
                    lines.append(Line{prev->quote > 0 && b.quote > 0 ? QString(std::min(prev->quote, b.quote), u'>')
                                                                     : QString()});
            }
            const QString prefix = b.quote > 0 ? QString(b.quote, u'>') + u' ' : QString();
            const bool code = b.kind == Kind::Code;
            QStringList blockLines = b.lines;
            if (code) {
                // The line break before `</code></pre>` ends the last line (a browser shows no
                // empty line there); a blank line before it is kept.
                if (blockLines.size() > 1 && blockLines.last().isEmpty())
                    blockLines.removeLast();
                const QString f = detail::codeFenceFor(blockLines.join(u'\n'));
                blockLines.prepend(f + b.lang);
                blockLines.append(f);
            }
            for (qsizetype k = 0; k < blockLines.size(); ++k) {
                const QString &l = blockLines.at(k);
                lines.append(Line{l.isEmpty() && !prefix.isEmpty() ? prefix.trimmed() : prefix + l,
                                  code && k > 0 && k + 1 < blockLines.size()});
            }
            prev = &b;
            pendingBlank = false;
        }
        // Outside code: no trailing whitespace, no runs of blank lines, no blank lines at the ends.
        QStringList out;
        bool lastBlank = true;
        for (Line &l : lines) {
            if (!l.code) {
                while (l.text.endsWith(u' ') || l.text.endsWith(u'\t'))
                    l.text.chop(1);
                if (out.isEmpty()) {
                    while (!l.text.isEmpty() && l.text.at(0).isSpace())
                        l.text.remove(0, 1);
                }
                const bool blank = l.text.isEmpty();
                if (blank && lastBlank)
                    continue;
                lastBlank = blank;
            } else {
                lastBlank = false;
            }
            out.append(l.text);
        }
        while (!out.isEmpty() && out.constLast().isEmpty())
            out.removeLast();
        return out.isEmpty() ? QString() : out.join(u'\n') + u'\n';
    }

    // --- blocks however they were read (QTextDocument's, the own HTML tree's) -----------------

    void rule(int quote) { add(OutBlock{.kind = Kind::Rule, .lines = {u"---"_s}, .quote = quote}); }

    /// A heading's content (bold is implied there).
    void heading(int level, QList<Run> runs, int quote)
    {
        const QString text = m_inline.write(std::move(runs)).replace(u'\n', u' ').trimmed();
        if (text.isEmpty())
            return;
        add(OutBlock{.kind = Kind::Heading, .lines = {QString(level, u'#') + u' ' + text}, .quote = quote});
    }

    /// A paragraph (a task when it starts with a checkbox); `tightTop` / `tightBottom`: no margin
    /// there (a `<div>` line).
    void paragraph(QList<Run> runs, int quote, bool tightTop, bool tightBottom)
    {
        std::optional<bool> task;
        const QString text = m_inline.write(std::move(runs), &task);
        if (task) {
            addItem(quote, QString(), taskMarker(*task), text);
            return;
        }
        if (text.trimmed().isEmpty()) {
            add(OutBlock{.kind = Kind::Blank, .quote = quote});
            return;
        }
        add(OutBlock{.kind = Kind::Paragraph,
                     .lines = text.split(u'\n'),
                     .quote = quote,
                     .tightTop = tightTop,
                     .tightBottom = tightBottom});
    }

    /// A list item: `number` for an ordered list's, nullopt for a bullet; `indent` its nesting
    /// (1 the outermost); `checkbox` a marker the item carries itself.
    void listItem(QList<Run> runs, std::optional<qint64> number, int indent, std::optional<bool> checkbox, int quote)
    {
        std::optional<bool> task;
        const QString text = m_inline.write(std::move(runs), &task);
        QString marker = task ? taskMarker(*task) : number ? QString::number(*number) + u". "_s : u"- "_s;
        if (checkbox)
            marker = taskMarker(*checkbox);
        addItem(quote, QString(std::clamp(indent, 1, 16) - 1, u'\t'), marker, text);
    }

    /// A line (or lines) of a code block: joined to the block before unless a language starts a new
    /// one, the quote differs, or the last ended (`bottomMargin`) and this one begins (`topMargin`).
    void codeLines(QString text, int quote, bool topMargin, bool bottomMargin)
    {
        text.replace(QChar(UncheckedBox), u"[ ]"_s).replace(QChar(CheckedBox), u"[x]"_s);
        QString lang;
        if (text.startsWith(QChar(LangOpen))) {
            const qsizetype close = text.indexOf(QChar(LangClose));
            if (close > 0) {
                lang = text.sliced(1, close - 1);
                text.remove(0, close + 1);
            }
        }
        if (!m_blocks.isEmpty() && lang.isEmpty()) {
            OutBlock &last = m_blocks.last();
            if (last.kind == Kind::Code && last.quote == quote && !(last.codeEnd && topMargin)) {
                last.lines.append(text.split(u'\n'));
                last.codeEnd = bottomMargin;
                return;
            }
        }
        add(OutBlock{
                .kind = Kind::Code, .lines = text.split(u'\n'), .quote = quote, .codeEnd = bottomMargin, .lang = lang});
    }

    /// A table: rows of cells, each cell its paragraphs' runs (nullopt: covered by a span); the
    /// first row's bold is implied.
    void table(const QList<QList<std::optional<QList<QList<Run>>>>> &rows)
    {
        const qsizetype cols =
                rows.isEmpty() ? 0 : std::ranges::max(rows, {}, &QList<std::optional<QList<QList<Run>>>>::size).size();
        if (rows.isEmpty() || cols <= 0)
            return;
        OutBlock out{.kind = Kind::Table};
        for (qsizetype r = 0; r < rows.size(); ++r) {
            QString row = u"|"_s;
            for (qsizetype c = 0; c < cols; ++c) {
                QString text; // its paragraphs, joined by spaces
                if (c < rows[r].size() && rows[r][c]) {
                    for (QList<Run> runs : *rows[r][c]) {
                        if (r == 0)
                            for (Run &run : runs)
                                run.style.bold = false;
                        const QString part = m_inline.write(std::move(runs)).replace(u'\n', u' ').trimmed();
                        if (!part.isEmpty())
                            text += text.isEmpty() ? part : u' ' + part;
                    }
                }
                row += u' ' + text.replace(u'|', u"\\|"_s) + u" |"_s;
            }
            out.lines.append(std::move(row));
            if (r == 0)
                out.lines.append(u'|' + u" --- |"_s.repeated(cols));
        }
        add(std::move(out));
    }

private:
    // --- QTextDocument's blocks ---------------------------------------------------------------------

    void block(const QTextBlock &b)
    {
        const QTextBlockFormat bf = b.blockFormat();
        const int quote = quoteLevel(bf);
        if (bf.hasProperty(QTextFormat::BlockTrailingHorizontalRulerWidth)) {
            rule(quote);
            return;
        }
        if (bf.nonBreakableLines()) {
            QString text = b.text();
            text.replace(QChar::LineSeparator, u'\n').replace(QChar::Nbsp, u' ');
            codeLines(std::move(text), quote, bf.topMargin() > 0, bf.bottomMargin() > 0);
            return;
        }
        if (QTextList *list = b.textList()) {
            const QTextListFormat lf = list->format();
            std::optional<qint64> number;
            // `<ol start="5">` counts from 5; the parts of a split list continue its numbering.
            if (lf.style() <= QTextListFormat::ListDecimal)
                number = list->itemNumber(b) + m_listStarts.value(list, listStart(lf));
            std::optional<bool> checkbox;
            if (const auto m = bf.marker(); m != QTextBlockFormat::MarkerType::NoMarker)
                checkbox = m == QTextBlockFormat::MarkerType::Checked;
            listItem(m_inline.runs(b, false), number, lf.indent(), checkbox, quote);
            return;
        }
        const int level = bf.headingLevel();
        if (level >= 1 && level <= 6) {
            heading(level, m_inline.runs(b, true), quote);
            return;
        }
        paragraph(m_inline.runs(b, false), quote, bf.topMargin() <= 0, bf.bottomMargin() <= 0);
    }

    /// A list item: `marker` before its first line, its other lines indented under it.
    void addItem(int quote, const QString &indent, const QString &marker, const QString &text)
    {
        OutBlock item{.kind = Kind::List, .quote = quote};
        const QStringList lines = text.split(u'\n');
        for (qsizetype k = 0; k < lines.size(); ++k)
            item.lines.append(indent + (k == 0 ? marker : u"  "_s) + lines[k].trimmed());
        add(std::move(item));
    }

    void table(QTextTable *t)
    {
        QList<QList<std::optional<QList<QList<Run>>>>> rows;
        for (int r = 0; r < t->rows(); ++r) {
            QList<std::optional<QList<QList<Run>>>> row;
            for (int c = 0; c < t->columns(); ++c) {
                const QTextTableCell cell = t->cellAt(r, c);
                if (!cell.isValid() || cell.row() != r || cell.column() != c) {
                    row.append(std::nullopt);
                    continue;
                }
                QList<QList<Run>> paragraphs;
                for (auto it = cell.begin(); !it.atEnd(); ++it)
                    if (it.currentBlock().isValid())
                        paragraphs.append(m_inline.runs(it.currentBlock(), false));
                row.append(std::move(paragraphs));
            }
            rows.append(std::move(row));
        }
        table(rows);
    }

    void add(OutBlock b) { m_blocks.append(std::move(b)); }

    InlineWriter m_inline;
    QHash<const QTextList *, qint64> m_listStarts; ///< see listPartStarts()
    QList<OutBlock> m_blocks;
};

// --- the own HTML tree's reader (M5: no QTextDocument) ----------------------------------------------
//
// Reads the prepared HTML (prepare(): images as brulion-img:N, checkboxes and code languages as
// private-use characters, quotes as margins, marks as backgrounds) parsed by io/htmldom into the
// writers' blocks and runs, as QTextDocument's reading of the same HTML gave them: block elements
// end the block before them and start their own, text is collapsed as HTML collapses it (none in
// <pre>), inline elements and their styles become the runs' styles.

/// Plain text of the blocks TreeReader reads (htmlToPlainText()): each block a line (or lines),
/// list items without markers, a table's cells each a line, images left out, as QTextDocument's
/// toPlainText() gave it.
class PlainSink {
public:
    void rule(int) { line(QString()); }
    void heading(int, const QList<Run> &runs, int) { line(textOf(runs)); }
    void paragraph(const QList<Run> &runs, int, bool, bool) { line(textOf(runs)); }
    void listItem(const QList<Run> &runs, std::optional<qint64>, int, std::optional<bool>, int) { line(textOf(runs)); }
    void codeLines(QString text, int, bool, bool)
    {
        // (A code block's language is no text of it.)
        if (text.startsWith(QChar(LangOpen))) {
            const qsizetype close = text.indexOf(QChar(LangClose));
            if (close > 0)
                text.remove(0, close + 1);
        }
        line(text);
    }
    void table(const QList<QList<std::optional<QList<QList<Run>>>>> &rows)
    {
        for (const auto &row : rows)
            for (const auto &cell : row)
                if (cell)
                    for (const QList<Run> &paragraph : *cell)
                        line(textOf(paragraph));
    }

    QString text() const { return m_lines.join(u'\n'); }

private:
    static QString textOf(const QList<Run> &runs)
    {
        QString out;
        for (const Run &r : runs)
            out += r.text;
        return out;
    }
    void line(QString text)
    {
        text.replace(QChar::Nbsp, u' ').replace(QChar::LineSeparator, u'\n');
        text.replace(QChar(UncheckedBox), u"[ ]"_s).replace(QChar(CheckedBox), u"[x]"_s);
        m_lines.append(text);
    }

    QStringList m_lines;
};

template<typename Sink>
class TreeReader {
public:
    TreeReader(const html::Document &doc, Sink &writer) : m_doc(doc), m_writer(writer) { }

    void read()
    {
        walk(0, Style{}, 0);
        flush();
    }

private:
    enum class BlockKind : quint8 { Paragraph, Heading, Item };
    struct List {
        bool ordered = false;
        qint64 next = 1;
    };
    struct Block {
        BlockKind kind = BlockKind::Paragraph;
        int level = 0; ///< a heading's
        int quote = 0;
        bool tightTop = true; ///< a <div>'s or a bare text's: no margins
        bool tightBottom = true;
        bool explicitEmpty = false;   ///< an element of its own: an empty one is a blank block
        std::optional<qint64> number; ///< an ordered list item's
        int list = -1;                ///< an item's list (index into m_lists)
        int indent = 0;
        QList<Run> runs;
        // Ended by its end tag, but not yet followed by another block: QTextDocument puts an
        // image after it into it, and text too after a <div> (no margins) — not after the others.
        bool closed = false;
        bool joinsText = false;
    };
    static Block blockOf(BlockKind kind, int quote, bool margins = false)
    {
        Block b;
        b.kind = kind;
        b.quote = quote;
        b.tightTop = b.tightBottom = !margins;
        return b;
    }
    // A table being read: rows of cells, each cell's paragraphs; m_cell its current paragraphs.
    struct Table {
        QList<QList<std::optional<QList<QList<Run>>>>> rows;
    };

    static bool isDropped(QStringView tag)
    {
        static const QStringList dropped = {u"script"_s,   u"style"_s,  u"noscript"_s, u"template"_s, u"iframe"_s,
                                            u"object"_s,   u"embed"_s,  u"svg"_s,      u"math"_s,     u"canvas"_s,
                                            u"video"_s,    u"audio"_s,  u"head"_s,     u"title"_s,    u"select"_s,
                                            u"textarea"_s, u"button"_s, u"noframes"_s, u"noembed"_s};
        return dropped.contains(tag);
    }
    static bool isParagraphLike(QStringView tag)
    {
        static const QStringList blocks = {u"p"_s,    u"div"_s,  u"center"_s,  u"dt"_s,   u"dd"_s,       u"dl"_s,
                                           u"body"_s, u"html"_s, u"caption"_s, u"form"_s, u"fieldset"_s, u"legend"_s};
        return blocks.contains(tag);
    }

    /// The style an inline element (and its `style` attribute) adds.
    static Style styled(const html::Node &n, Style s)
    {
        const QString &t = n.name;
        if (t == u"b" || t == u"strong" || t == u"th")
            s.bold = true;
        else if (t == u"i" || t == u"em" || t == u"cite" || t == u"dfn" || t == u"var")
            s.italic = true;
        else if (t == u"s" || t == u"strike" || t == u"del")
            s.strike = true;
        else if (t == u"code" || t == u"tt" || t == u"kbd" || t == u"samp")
            s.code = true;
        else if (t == u"a") {
            if (const auto href = n.attribute(u"href"))
                s.href = *href;
        }
        if (const auto css = n.attribute(u"style")) {
            for (const QStringView decl : QStringView(*css).split(u';')) {
                const qsizetype colon = decl.indexOf(u':');
                if (colon < 0)
                    continue;
                const QString prop = decl.first(colon).trimmed().toString().toLower();
                const QString value = decl.sliced(colon + 1).trimmed().toString().toLower();
                if (prop == u"font-weight")
                    s.bold = value == u"bold" || value == u"bolder" || value.toInt() >= 600;
                else if (prop == u"font-style")
                    s.italic = value == u"italic" || value == u"oblique";
                else if (prop == u"text-decoration" || prop == u"text-decoration-line")
                    s.strike = s.strike || value.contains(u"line-through");
                else if (prop == u"font-family")
                    s.code = s.code || std::ranges::any_of(value.split(u','), isMonospaceFamily);
                else if (prop == u"background-color" || prop == u"background")
                    s.highlight = !value.isEmpty() && value != u"transparent" && value != u"white" && value != u"#fff"
                                  && value != u"#ffffff" && value != u"inherit" && value != u"none"
                                  && !value.startsWith(u"rgba(0, 0, 0, 0") && !value.startsWith(u"rgba(255, 255, 255");
            }
        }
        return s;
    }

    static Style codeStyle()
    {
        Style s;
        s.code = true;
        return s;
    }

    static int quoteOf(const html::Node &n, int quote)
    {
        return n.name == u"blockquote" ? std::min(quote + 1, 8) : quote;
    }

    /// What follows a closed block: into it (`join`), or into a new bare block.
    void reopen(bool join)
    {
        if (!m_block.closed)
            return;
        if (join) {
            m_block.closed = false;
            return;
        }
        flush();
        m_block = blockOf(BlockKind::Paragraph, m_quote);
    }

    void appendText(const QString &raw, const Style &style)
    {
        if (m_block.closed) {
            if (std::ranges::all_of(
                        raw, [](QChar c) { return c == u' ' || c == u'\t' || c == u'\n' || c == u'\r' || c == u'\f'; }))
                return;
            reopen(m_block.joinsText);
        }
        QString t;
        t.reserve(raw.size());
        for (const QChar c : raw) {
            const bool space = c == u' ' || c == u'\t' || c == u'\n' || c == u'\r' || c == u'\f';
            if (!space) {
                t += c;
                continue;
            }
            if (!t.isEmpty() && t.back() == u' ')
                continue;
            if (t.isEmpty() && atBlockStartOrSpace())
                continue;
            t += u' ';
        }
        appendRun(t, style);
    }

    bool atBlockStartOrSpace() const
    {
        for (auto it = m_block.runs.crbegin(); it != m_block.runs.crend(); ++it) {
            if (it->image >= 0)
                return false;
            if (!it->text.isEmpty())
                return it->text.back() == u' ' || it->text.back() == QChar::LineSeparator;
        }
        return true;
    }

    void appendRun(const QString &t, const Style &style)
    {
        if (t.isEmpty())
            return;
        if (!m_block.runs.isEmpty() && m_block.runs.last().image < 0 && m_block.runs.last().style == style)
            m_block.runs.last().text += t;
        else
            m_block.runs.append(Run{style, t, -1});
    }

    static bool hasContent(const Block &b)
    {
        return std::ranges::any_of(b.runs, [](const Run &r) { return r.image >= 0 || !r.text.isEmpty(); });
    }

    static bool startsBlock(QStringView tag)
    {
        static const QStringList blocks = {u"p"_s,   u"div"_s,    u"ul"_s,         u"ol"_s,   u"li"_s,      u"table"_s,
                                           u"pre"_s, u"h1"_s,     u"h2"_s,         u"h3"_s,   u"h4"_s,      u"h5"_s,
                                           u"h6"_s,  u"hr"_s,     u"dl"_s,         u"dt"_s,   u"dd"_s,      u"menu"_s,
                                           u"dir"_s, u"center"_s, u"blockquote"_s, u"form"_s, u"fieldset"_s};
        return blocks.contains(tag);
    }

    /// The block read so far, to the writer (or the table cell being read).
    void flush()
    {
        Block b = std::exchange(m_block, blockOf(BlockKind::Paragraph, m_quote));
        const bool content = hasContent(b);
        // (An empty list item is no item: QTextDocument numbers only those with something in.)
        if (!content && (!b.explicitEmpty || b.kind == BlockKind::Item))
            return;
        if (b.kind == BlockKind::Item && b.list >= 0 && std::size_t(b.list) < m_lists.size()
            && m_lists[std::size_t(b.list)].ordered)
            b.number = m_lists[std::size_t(b.list)].next++;
        if (b.kind == BlockKind::Heading) // (bold is implied there)
            for (Run &r : b.runs)
                r.style.bold = false;
        if (m_cell) {
            m_cell->append(std::move(b.runs));
            return;
        }
        switch (b.kind) {
        case BlockKind::Heading: m_writer.heading(b.level, std::move(b.runs), b.quote); break;
        case BlockKind::Item: m_writer.listItem(std::move(b.runs), b.number, b.indent, std::nullopt, b.quote); break;
        case BlockKind::Paragraph: m_writer.paragraph(std::move(b.runs), b.quote, b.tightTop, b.tightBottom); break;
        }
    }

    void startBlock(Block b)
    {
        flush();
        m_block = std::move(b);
    }

    /// After a block element's end tag: the block stays open to what QTextDocument would put in
    /// it (see Block::closed); `joinsText` for a <div>'s.
    void endBlock(bool joinsText = false)
    {
        m_block.closed = true;
        m_block.joinsText = joinsText;
    }

    void walk(int index, const Style &style, int depth)
    {
        const html::Node &n = m_doc.node(index);
        if (n.kind == html::Node::Kind::Text) {
            if (m_pre)
                m_preText += n.text;
            else
                appendText(n.text, style);
            return;
        }
        const QString &t = n.name;
        if (index != 0 && isDropped(t))
            return;
        if (depth > 200) // (the parser's depth keeps this shallow; a guard all the same)
            return;
        if (m_pre) {
            if (t == u"br")
                m_preText += u'\n';
            for (const int c : n.children)
                walk(c, style, depth + 1);
            return;
        }
        if (t == u"br") {
            reopen(m_block.joinsText);
            appendRun(QString(QChar::LineSeparator), style);
            return;
        }
        if (t == u"img") {
            reopen(true);
            const QString src = n.attribute(u"src").value_or(QString());
            const int image = src.startsWith(ImageScheme) ? QStringView(src).sliced(ImageScheme.size()).toInt() : -1;
            m_block.runs.append(Run{style, QString(), image});
            return;
        }
        if (t == u"hr") {
            flush();
            m_writer.rule(m_quote);
            m_block = blockOf(BlockKind::Paragraph, m_quote);
            return;
        }
        if (t == u"pre") {
            flush();
            m_pre = true;
            m_preText.clear();
            for (const int c : n.children)
                walk(c, style, depth + 1);
            m_pre = false;
            QString text = m_preText;
            // (A line break right after <pre> is no line of it.)
            if (text.startsWith(u"\r\n"))
                text.remove(0, 2);
            else if (text.startsWith(u'\n'))
                text.remove(0, 1);
            text.replace(u"\r\n"_s, u"\n"_s).replace(u'\r', u'\n').replace(QChar::Nbsp, u' ');
            if (m_cell)
                m_cell->append(QList<Run>{Run{codeStyle(), text.replace(u'\n', u' '), -1}});
            else
                m_writer.codeLines(text, m_quote, true, true);
            m_block = blockOf(BlockKind::Paragraph, m_quote);
            return;
        }
        if (t == u"table") {
            table(index, style, depth);
            return;
        }
        if (t == u"ul" || t == u"ol" || t == u"menu" || t == u"dir") {
            flush();
            List list;
            list.ordered = t == u"ol";
            list.next = n.attribute(u"start").value_or(u"1"_s).toLongLong();
            m_lists.push_back(list);
            for (const int c : n.children)
                walk(c, style, depth + 1);
            m_lists.pop_back();
            endBlock();
            return;
        }
        if (t == u"li") {
            Block item = blockOf(BlockKind::Item, m_quote);
            item.indent = int(m_lists.size());
            item.list = int(m_lists.size()) - 1;
            startBlock(std::move(item));
            for (const int c : n.children)
                walk(c, style, depth + 1);
            flush(); // (numbered while its list is the one open)
            endBlock();
            return;
        }
        if (t.size() == 2 && t[0] == u'h' && t[1] >= u'1' && t[1] <= u'6') {
            Block heading = blockOf(BlockKind::Heading, m_quote);
            heading.level = t[1].unicode() - u'0';
            startBlock(std::move(heading));
            for (const int c : n.children)
                walk(c, style, depth + 1);
            endBlock();
            return;
        }
        if (t == u"blockquote") {
            flush();
            const int outer = m_quote;
            m_quote = quoteOf(n, m_quote);
            m_block = blockOf(BlockKind::Paragraph, m_quote, true);
            for (const int c : n.children)
                walk(c, style, depth + 1);
            flush();
            m_quote = outer;
            m_block = blockOf(BlockKind::Paragraph, m_quote);
            return;
        }
        if (index != 0 && isParagraphLike(t)) {
            // A <p> or <div> right inside a list item with nothing yet: the item's own text.
            if (m_block.kind == BlockKind::Item && !m_block.closed && !hasContent(m_block)) {
                for (const int c : n.children)
                    walk(c, styled(n, style), depth + 1);
                return;
            }
            const bool margins = t == u"p";
            Block paragraph = blockOf(BlockKind::Paragraph, m_quote, margins);
            // (An element with no block inside it: an empty one is a blank block.)
            paragraph.explicitEmpty =
                    (t == u"p" || t == u"div") && std::ranges::none_of(n.children, [&](int c) {
                        return m_doc.node(c).kind == html::Node::Kind::Element && startsBlock(m_doc.node(c).name);
                    });
            startBlock(std::move(paragraph));
            for (const int c : n.children)
                walk(c, styled(n, style), depth + 1);
            endBlock(t == u"div" || t == u"center");
            return;
        }
        const Style inner = index == 0 ? style : styled(n, style);
        for (const int c : n.children)
            walk(c, inner, depth + 1);
    }

    void table(int index, const Style &style, int depth)
    {
        flush();
        Table table;
        // Rows in order, whether in thead / tbody / tfoot or not.
        std::vector<int> rows;
        std::vector<int> stack{index};
        while (!stack.empty()) {
            const int i = stack.back();
            stack.pop_back();
            const html::Node &n = m_doc.node(i);
            for (auto it = n.children.crbegin(); it != n.children.crend(); ++it) {
                const html::Node &c = m_doc.node(*it);
                if (c.isElement(u"tr"))
                    rows.push_back(*it);
                else if (c.isElement(u"thead") || c.isElement(u"tbody") || c.isElement(u"tfoot"))
                    stack.push_back(*it);
            }
        }
        std::ranges::sort(rows);
        // Spans: cells covered by a rowspan from above, per column.
        QList<int> coveredBelow;
        for (const int r : rows) {
            QList<std::optional<QList<QList<Run>>>> row;
            qsizetype col = 0;
            const auto skipCovered = [&] {
                while (col < coveredBelow.size() && coveredBelow[col] > 0) {
                    --coveredBelow[col];
                    row.append(std::nullopt);
                    ++col;
                }
            };
            for (const int c : m_doc.node(r).children) {
                const html::Node &cell = m_doc.node(c);
                if (!cell.isElement(u"td") && !cell.isElement(u"th"))
                    continue;
                skipCovered();
                QList<QList<Run>> paragraphs;
                QList<QList<Run>> *saved = m_cell;
                const Block savedBlock = std::exchange(m_block, blockOf(BlockKind::Paragraph, m_quote));
                m_cell = &paragraphs;
                for (const int k : cell.children)
                    walk(k, styled(cell, style), depth + 1);
                flush();
                m_cell = saved;
                m_block = savedBlock;
                row.append(std::move(paragraphs));
                const int colspan = std::clamp(cell.attribute(u"colspan").value_or(u"1"_s).toInt(), 1, 64);
                const int rowspan = std::clamp(cell.attribute(u"rowspan").value_or(u"1"_s).toInt(), 1, 1000);
                if (coveredBelow.size() < col + colspan)
                    coveredBelow.resize(col + colspan);
                coveredBelow[col] = rowspan - 1;
                for (int k = 1; k < colspan; ++k) {
                    row.append(std::nullopt);
                    coveredBelow[col + k] = rowspan - 1;
                }
                col += colspan;
            }
            skipCovered();
            table.rows.append(std::move(row));
        }
        if (m_cell) { // (a table in a cell: its text joins the cell's)
            for (const auto &row : table.rows)
                for (const auto &cell : row)
                    if (cell)
                        for (const auto &paragraph : *cell)
                            m_cell->append(paragraph);
        } else {
            m_writer.table(table.rows);
        }
        m_block = blockOf(BlockKind::Paragraph, m_quote);
    }

    const html::Document &m_doc;
    Sink &m_writer;
    Block m_block;
    int m_quote = 0;
    std::vector<List> m_lists;
    bool m_pre = false;
    QString m_preText;
    QList<QList<Run>> *m_cell = nullptr; ///< a table cell's paragraphs, while one is read
};

bool isAsciiPunctuation(QChar c)
{
    const char16_t u = c.unicode();
    return (u >= 0x21 && u <= 0x2F) || (u >= 0x3A && u <= 0x40) || (u >= 0x5B && u <= 0x60) || (u >= 0x7B && u <= 0x7E);
}

QChar at(QStringView s, qsizetype i)
{
    return i >= 0 && i < s.size() ? s[i] : QChar();
}

// --- dollars of plain text -----------------------------------------------------------------------
//
// Plain text never means a formula, but its dollars can pair into one (docs/SYNTAX.md §11):
// "Cena $10, Netflix 15$". The opening dollar of each formula findMathSpans() finds is escaped,
// in rounds: escaping one can let another pair ("$a $b$ c$": first "$b$", then "$a \$b$ c$"),
// so after MaxDollarRounds rounds every dollar left that may change is escaped at once.

constexpr int MaxDollarRounds = 6;

/// Whether `s[i]` follows an odd number of backslashes (it is escaped).
bool escapedAt(QStringView s, qsizetype i)
{
    qsizetype n = 0;
    while (i - n > 0 && s[i - n - 1] == u'\\')
        ++n;
    return n % 2 == 1;
}

/// The positions in `masked` (text as the editor scans it for formulas: code masked) of the
/// dollars to escape in one round: the opening dollar(s) of each formula, or the closing one(s)
/// when the opening ones must stay (`fixed(k)`: the dollar at k is not text: a URL's, a
/// formula's the importer wrote); with `all`, every dollar that may change once any formula is
/// left that has one. With `offset` added.
template<typename Fixed>
QList<qsizetype> dollarsToEscape(QStringView masked, qsizetype offset, const Fixed &fixed, bool all)
{
    QList<qsizetype> found;
    if (!masked.contains(u'$'))
        return found;
    for (const auto spans = markdown::findMathSpans(masked); const markdown::MathSpan &s : spans) {
        const qsizetype n = s.display ? 2 : 1;
        const qsizetype before = found.size();
        for (qsizetype k = 0; k < n; ++k) {
            if (!fixed(s.from + k))
                found.append(s.from + k);
        }
        if (found.size() == before) {
            for (qsizetype k = n; k > 0; --k) {
                if (!fixed(s.to - k))
                    found.append(s.to - k);
            }
        }
    }
    if (all && !found.isEmpty()) {
        found.clear();
        for (qsizetype k = 0; k < masked.size(); ++k) {
            if (masked[k] == u'$' && !fixed(k) && !escapedAt(masked, k))
                found.append(k);
        }
    }
    for (qsizetype &k : found)
        k += offset;
    return found;
}

/// `text` with a backslash before each of the positions `at` (sorted, distinct).
QString withBackslashes(const QString &text, const QList<qsizetype> &at)
{
    QString out;
    out.reserve(text.size() + at.size());
    qsizetype last = 0;
    for (const qsizetype p : at) {
        out += QStringView(text).sliced(last, p - last);
        out += u'\\';
        last = p;
    }
    out += QStringView(text).sliced(last);
    return out;
}

void protectLinks(QStringView masked, QList<bool> &fixed);

/// Escaped plain text (escapeMarkdownText()) without dollars that pair into a formula. All its
/// dollars are text; it holds no code (backticks are escaped) and no link syntax but bare URLs,
/// which keep their dollars ("https://x.org/?p=$5 … 10$": the closing one is escaped).
QString escapeTextDollars(QString text)
{
    for (int round = 0; round < MaxDollarRounds && text.contains(u'$'); ++round) {
        const QString masked = markdown::maskInlineCode(text);
        QList<bool> fixed(masked.size(), false);
        protectLinks(masked, fixed);
        const QList<qsizetype> at =
                dollarsToEscape(masked, 0, [&fixed](qsizetype k) { return fixed.at(k); }, round + 1 == MaxDollarRounds);
        if (at.isEmpty())
            break;
        text = withBackslashes(text, at);
    }
    return text;
}

/// A block's lines as the editor scans them for formulas: the formula marks left out, `source`
/// gives each character's position in the note, `fixed` the characters of the importer's own
/// formulas and (protectLinks()) of link targets.
struct DollarScan {
    QString text;
    QList<qsizetype> source;
    QList<bool> fixed;
};

DollarScan dollarScan(const QString &md, qsizetype from, qsizetype to)
{
    DollarScan s;
    s.text.reserve(to - from);
    s.source.reserve(to - from);
    s.fixed.reserve(to - from);
    bool formula = false;
    for (qsizetype k = from; k < to; ++k) {
        const QChar c = md[k];
        if (c == QChar(detail::FormulaOpen) || c == QChar(detail::FormulaClose)) {
            formula = c == QChar(detail::FormulaOpen);
            continue;
        }
        s.text += c;
        s.source.append(k);
        s.fixed.append(formula);
    }
    return s;
}

/// Fence run at the start of `line` that opens a fenced code block (3+ backticks without a
/// backtick in the info string, or 3+ tildes): its character and length.
std::optional<std::pair<QChar, qsizetype>> fenceOpening(QStringView line)
{
    if (line.isEmpty() || (line[0] != u'`' && line[0] != u'~'))
        return std::nullopt;
    qsizetype n = 0;
    while (n < line.size() && line[n] == line[0])
        ++n;
    if (n < 3 || (line[0] == u'`' && line.sliced(n).contains(u'`')))
        return std::nullopt;
    return std::pair{line[0], n};
}

/// The lines of a block as the editor renders them for formulas (InlineRenderer): fenced code
/// inside a list item or quote and lines that hold only quote markers are blanked (spaces), so
/// they end a formula like a blank line; `key:: value` properties take part, but their dollars are
/// values and stay `fixed`; a callout's title is rendered apart from its text (a blank line is put
/// between them, a character of no source). A line's indentation, quote markers and list marker
/// are skipped first.
void leaveOutLines(DollarScan &s, bool callout)
{
    QString &text = s.text;
    std::optional<std::pair<QChar, qsizetype>> fence;
    for (qsizetype start = 0; start <= text.size();) {
        qsizetype end = text.indexOf(u'\n', start);
        if (end < 0)
            end = text.size();
        const QStringView line = QStringView(text).sliced(start, end - start);
        qsizetype c = 0;
        while (c < line.size() && (line[c] == u' ' || line[c] == u'\t' || line[c] == u'>'))
            ++c;
        qsizetype m = c;
        if (m < line.size() && (line[m] == u'-' || line[m] == u'*' || line[m] == u'+')) {
            ++m;
        } else {
            while (m < line.size() && m - c < 9 && line[m] >= u'0' && line[m] <= u'9')
                ++m;
            m = m > c && m < line.size() && (line[m] == u'.' || line[m] == u')') ? m + 1 : c;
        }
        const bool marker = m > c && (m == line.size() || line[m] == u' ' || line[m] == u'\t');
        if (marker) {
            c = m;
            while (c < line.size() && (line[c] == u' ' || line[c] == u'\t'))
                ++c;
        }
        const QStringView content = line.sliced(c);
        // A line with only a list marker ("> -") shows its bullet: no blank line.
        bool blank = !marker && content.trimmed().isEmpty();
        if (fence) {
            blank = true;
            const QStringView t = content.trimmed();
            if (t.size() >= fence->second && std::ranges::all_of(t, [&](QChar ch) { return ch == fence->first; }))
                fence.reset();
        } else if (const auto open = fenceOpening(content)) {
            fence = open;
            blank = true;
        } else if (markdown::matchPropertyLine(content)) {
            for (qsizetype k = start + c; k < end; ++k)
                s.fixed[k] = true;
        }
        if (blank) {
            for (qsizetype k = start; k < end; ++k)
                text[k] = u' ';
        }
        if (callout && start == 0 && end < text.size()) {
            text.insert(end, u'\n');
            s.source.insert(end, -1);
            s.fixed.insert(end, true);
            ++end;
        }
        start = end + 1;
    }
}

/// Mark as `fixed` what the editor reads as a link target, not as text: Markdown link and image
/// destinations, autolinks, wiki links, block references and bare URLs, found by the editor's
/// rules (markdown/inline.cpp: a bare URL is http(s) after a space or "(*_~\"'[>" and runs to a
/// space, "<", ">", "\"" or a backtick; a raw HTML tag is text). Their dollars are never escaped;
/// they still pair with others, as in the editor. Line by line, in linear time: "<a<a<a…" or
/// "[[[[…" without a closing one never search the rest of the line again.
void protectLinks(QStringView masked, QList<bool> &fixed)
{
    /// The first `needle` at or after a position of the line (-1: none), remembered: the searches
    /// of a line go forward, so each one goes on where the last one stopped.
    struct Search {
        QStringView needle;
        qsizetype from = -1;
        qsizetype at = -1;
    };
    const auto urlPreceder = [](QChar c) { return c.isSpace() || QStringView(u"(*_~\"'[>").contains(c); };
    const auto urlEnds = [](QChar c) { return c.isSpace() || QStringView(u"<>\"`").contains(c); };
    const qsizetype n = masked.size();
    for (qsizetype lineFrom = 0; lineFrom < n;) {
        qsizetype stop = masked.indexOf(u'\n', lineFrom);
        if (stop < 0)
            stop = n;
        Search gt{u">"}, paren{u")"}, brackets{u"]]"}, parens{u"))"};
        const auto find = [&](Search &s, qsizetype from) {
            if (s.from < 0 || from < s.from || (s.at >= 0 && s.at < from)) {
                const qsizetype k = from < stop ? masked.sliced(from, stop - from).indexOf(s.needle) : -1;
                s.from = from;
                s.at = k < 0 ? -1 : from + k;
            }
            return s.at;
        };
        for (qsizetype i = lineFrom; i < stop; ++i) {
            const QChar c = masked[i];
            const QChar next = i + 1 < stop ? masked[i + 1] : QChar();
            if (c == u'\\') {
                ++i;
                continue;
            }
            qsizetype end = -1;
            if (c == u']' && next == u'(') {
                qsizetype j = i + 2;
                if (j < stop && masked[j] == u'<') {
                    const qsizetype close = find(gt, j);
                    j = close < 0 ? stop : close;
                }
                const qsizetype close = find(paren, j);
                end = close < 0 ? stop : close + 1;
            } else if (c == u'<' && next.isLetter()) {
                // An autolink (<https://…>, <name@host>); scanned up to the next "<" at most.
                qsizetype j = i + 1;
                bool target = false;
                while (j < stop && masked[j] != u'>' && masked[j] != u'<' && !masked[j].isSpace()) {
                    target = target || masked[j] == u':' || masked[j] == u'@';
                    ++j;
                }
                if (target && j < stop && masked[j] == u'>')
                    end = j + 1;
            } else if ((c == u'[' && next == u'[') || (c == u'(' && next == u'(')) {
                const qsizetype close = find(c == u'[' ? brackets : parens, i + 2);
                end = close < 0 ? i + 2 : close + 2;
            } else if ((c == u'h' || c == u'H') && (i == lineFrom || urlPreceder(masked[i - 1]))) {
                const QStringView rest = masked.sliced(i, std::min<qsizetype>(8, stop - i));
                if (rest.startsWith(u"https://", Qt::CaseInsensitive)
                    || rest.startsWith(u"http://", Qt::CaseInsensitive)) {
                    end = i;
                    while (end < stop && !urlEnds(masked[end]))
                        ++end;
                }
            }
            if (end > i) {
                for (qsizetype k = i; k < end; ++k)
                    fixed[k] = true;
                i = end - 1;
            }
        }
        lineFrom = stop + 1;
    }
}

/// The dollars to escape in one round (see escapeTextFormulas()), as positions in `md`.
QList<qsizetype> strayDollarsOf(const QString &md, bool all)
{
    QList<qsizetype> lineStarts{0};
    for (qsizetype i = 0; i < md.size(); ++i) {
        if (md[i] == u'\n')
            lineStarts.append(i + 1);
    }
    const markdown::BlockDocument doc(md);
    QList<qsizetype> out;
    for (int i = 0; i < doc.count(); ++i) {
        const markdown::BlockEntry &e = doc.at(i);
        if (e.kind == BlockKind::Code || e.kind == BlockKind::Html || e.kind == BlockKind::Frontmatter
            || e.kind == BlockKind::Rule)
            continue;
        const qsizetype first = e.line;
        const qsizetype last = i + 1 < doc.count() ? doc.at(i + 1).line : lineStarts.size();
        if (first < 0 || first >= lineStarts.size() || last <= first)
            continue;
        const qsizetype from = lineStarts[first];
        const qsizetype to = last < lineStarts.size() ? lineStarts[last] - 1 : md.size();
        if (!QStringView(md).sliced(from, to - from).contains(u'$'))
            continue;
        DollarScan s = dollarScan(md, from, to);
        QList<qsizetype> local;
        if (e.kind == BlockKind::Table) {
            // Each cell on its own, split as the editor splits the rows (calc::splitTableRow(): at
            // every `|` without a backslash before it, also inside code) and with its own code
            // masked: "| $15 | 10$ |" holds two prices. A formula cell of the body (`=…`) shows
            // its result.
            const QStringView t = s.text;
            int row = 0;
            for (qsizetype rowFrom = 0; rowFrom <= t.size(); ++row) {
                qsizetype rowTo = t.indexOf(u'\n', rowFrom);
                if (rowTo < 0)
                    rowTo = t.size();
                for (qsizetype cellFrom = rowFrom; cellFrom <= rowTo;) {
                    qsizetype cellTo = cellFrom;
                    while (cellTo < rowTo && (t[cellTo] != u'|' || (cellTo > rowFrom && t[cellTo - 1] == u'\\')))
                        ++cellTo;
                    const QStringView cell = t.sliced(cellFrom, cellTo - cellFrom);
                    if (cell.contains(u'$') && !(row >= 2 && cell.trimmed().startsWith(u'='))) {
                        const QString masked = markdown::maskInlineCode(cell);
                        QList<bool> fixed = s.fixed.mid(cellFrom, cellTo - cellFrom);
                        protectLinks(masked, fixed);
                        local += dollarsToEscape(masked, cellFrom, [&fixed](qsizetype k) { return fixed.at(k); }, all);
                    }
                    cellFrom = cellTo + 1;
                }
                rowFrom = rowTo + 1;
            }
        } else {
            leaveOutLines(s, e.kind == BlockKind::Callout);
            const QString masked = markdown::maskInlineCode(s.text);
            protectLinks(masked, s.fixed);
            local = dollarsToEscape(masked, 0, [&s](qsizetype k) { return s.fixed.at(k); }, all);
        }
        for (const qsizetype k : std::as_const(local))
            out.append(s.source.at(k));
    }
    std::ranges::sort(out);
    out.erase(std::ranges::unique(out).begin(), out.end());
    return out;
}

// --- math formulas of a page ---------------------------------------------------------------------

/// `tex` for a table cell: a bar would end the cell, so it becomes `\vert` (`\|` `\Vert`).
QString texWithoutBars(const QString &tex)
{
    QString out;
    out.reserve(tex.size() + 8);
    const auto command = [&](const QString &name, qsizetype next) {
        out += name;
        if (next < tex.size() && tex[next].isLetter())
            out += u' ';
    };
    for (qsizetype i = 0; i < tex.size(); ++i) {
        const QChar c = tex[i];
        if (c == u'\\' && i + 1 < tex.size()) {
            if (tex[i + 1] == u'|')
                command(u"\\Vert"_s, i + 2);
            else
                out += QString(c) + tex[i + 1];
            ++i;
        } else if (c == u'|') {
            command(u"\\vert"_s, i + 1);
        } else {
            out += c;
        }
    }
    return out;
}

/// The formula as Markdown: `$…$` / `$$…$$` between the formula marks when the editor reads the
/// whole as one formula (`isFormula`), else a code span with its TeX.
QString formulaMarkdown(const detail::MathFormula &formula, bool inTable, bool *isFormula)
{
    const QString tex = inTable ? texWithoutBars(formula.tex).trimmed() : formula.tex;
    const QString source = formula.display ? QString(u"$$"_s + tex + u"$$"_s) : QString(u"$"_s + tex + u"$"_s);
    *isFormula = false;
    if (!tex.contains(u'`') && markdown::maskInlineCode(source) == source) {
        const QList<markdown::MathSpan> spans = markdown::findMathSpans(source);
        if (spans.size() == 1 && spans.first().from == 0 && spans.first().to == source.size()) {
            *isFormula = true;
            return QChar(detail::FormulaOpen) + source + QChar(detail::FormulaClose);
        }
    }
    return codeSpan(inTable ? QString(formula.tex).replace(u'|', u"\\|"_s) : formula.tex);
}

/// `markdown` with the math slots of detail::extractMath() replaced by their formulas between the
/// formula marks. A letter, a digit or a dollar touching a formula is parted from it by a space
/// ("Niech$x$" and "$x$ów" are no formulas), a formula in a table row has no bars.
QString putFormulas(const QString &markdown, const QList<detail::MathFormula> &formulas)
{
    if (!markdown.contains(QChar(detail::MathSlotOpen)))
        return markdown;
    const auto touches = [](QChar c) { return c.isLetterOrNumber() || c == u'$' || c == QChar(detail::FormulaClose); };
    QString out;
    out.reserve(markdown.size() + 64);
    for (qsizetype i = 0; i < markdown.size(); ++i) {
        const QChar c = markdown[i];
        if (c == QChar(detail::MathSlotClose))
            continue;
        if (c != QChar(detail::MathSlotOpen)) {
            out += c;
            continue;
        }
        const qsizetype close = markdown.indexOf(QChar(detail::MathSlotClose), i + 1);
        if (close < 0)
            break;
        bool ok = false;
        const int index = markdown.sliced(i + 1, close - i - 1).toInt(&ok);
        i = close;
        if (!ok || index < 0 || index >= formulas.size())
            continue;
        const qsizetype lineStart = out.lastIndexOf(u'\n') + 1;
        bool isFormula = false;
        const QString text =
                formulaMarkdown(formulas.at(index), lineStart < out.size() && out[lineStart] == u'|', &isFormula);
        if (isFormula && !out.isEmpty() && touches(out.back()))
            out += u' ';
        out += text;
        if (isFormula && i + 1 < markdown.size() && touches(markdown[i + 1]))
            out += u' ';
    }
    return out;
}

} // namespace

QString detail::escapeTextFormulas(const QString &markdown)
{
    QString md = markdown;
    for (int round = 0; round < MaxDollarRounds && md.contains(u'$'); ++round) {
        const QList<qsizetype> at = strayDollarsOf(md, round + 1 == MaxDollarRounds);
        if (at.isEmpty())
            break;
        md = withBackslashes(md, at);
    }
    return md;
}

QString escapeMarkdownText(QStringView text, bool lineStart, bool linkLabel)
{
    QString out;
    out.reserve(text.size() + 8);
    for (qsizetype i = 0; i < text.size(); ++i) {
        const QChar c = text[i];
        const QChar prev = at(text, i - 1);
        const QChar next = at(text, i + 1);
        bool escape = false;
        switch (c.unicode()) {
        case u'\\': escape = isAsciiPunctuation(next) || next.isNull(); break;
        case u'`': escape = true; break;
        case u'*': escape = (!prev.isNull() && !prev.isSpace()) || (!next.isNull() && !next.isSpace()); break;
        case u'_':
            escape = (!prev.isLetterOrNumber() || !next.isLetterOrNumber())
                     && ((!prev.isNull() && !prev.isSpace()) || (!next.isNull() && !next.isSpace()));
            break;
        case u'[': escape = linkLabel || next == u'[' || next == u'^' || prev == u'!' || prev == u'['; break;
        case u']': escape = linkLabel || next == u'(' || next == u']' || prev == u']'; break;
        case u'<': escape = next.isLetter() || next == u'/' || next == u'!' || next == u'?'; break;
        case u'~': escape = next == u'~' && prev != u'~'; break;
        case u'=': escape = next == u'=' && prev != u'='; break;
        case u'%': escape = next == u'%' && prev != u'%'; break;
        case u'(': escape = next == u'(' && prev != u'('; break;
        case u'^': escape = prev.isNull() || prev.isSpace(); break;
        default: break;
        }
        if (escape)
            out += u'\\';
        out += c;
    }
    out = escapeTextDollars(std::move(out));
    if (!lineStart || out.isEmpty())
        return out;
    // Block syntax at the start of a line.
    static const QRegularExpression ordered(u"^(\\d{1,9})([.)])(\\s|$)"_s);
    static const QRegularExpression ruleLine(u"^(?:(?:-[ \\t]*){3,}|(?:_[ \\t]*){3,}|(?:\\\\\\*[ \\t]*){3,})$"_s);
    // Any one character in brackets is a task's checkbox (`[?]`, `[…]`: custom states).
    static const QRegularExpression checkbox(u"^\\[[^\\]\\r\\n]\\](?:\\s|$)"_s);
    const QChar first = out.at(0);
    const bool alone = out.size() == 1;
    const bool bullet = (first == u'-' || first == u'+' || first == u'*') && (alone || at(out, 1).isSpace());
    const bool heading = first == u'#' && (alone || at(out, 1) == u'#' || at(out, 1).isSpace());
    if (bullet || heading || first == u'>' || out.startsWith(u"~~~") || ruleLine.match(out).hasMatch()
        || checkbox.match(out).hasMatch())
        return u'\\' + out;
    if (const auto m = ordered.match(out); m.hasMatch())
        return m.captured(1) + u'\\' + out.sliced(m.capturedLength(1));
    return out;
}

std::optional<QString> detail::htmlAttribute(const QString &attributes, const QString &name)
{
    return attribute(attributes, name);
}

QString detail::decodeHtmlEntities(const QString &text)
{
    return decodeEntities(text);
}

QString detail::removeElements(const QString &html, const QStringList &tags, bool *removed)
{
    // Elements whose content browsers read as raw text: never closed, they run to the end.
    static const QStringList rawText = {u"script"_s, u"style"_s, u"iframe"_s, u"noscript"_s, u"noembed"_s, u"xmp"_s};
    const auto nameAt = [&](qsizetype i) -> QString {
        for (const QString &tag : tags) {
            if (QStringView(html).sliced(i).startsWith(tag, Qt::CaseInsensitive)) {
                const qsizetype end = i + tag.size();
                if (end == html.size() || !html[end].isLetterOrNumber())
                    return tag;
            }
        }
        return {};
    };
    QSet<QString> unclosed; // tags without an end tag after the position searched last
    QString out;
    qsizetype pos = 0;
    for (qsizetype i = html.indexOf(u'<'); i >= 0; i = html.indexOf(u'<', i + 1)) {
        if (i < pos)
            continue;
        const QString tag = i + 1 < html.size() ? nameAt(i + 1) : QString();
        if (tag.isEmpty())
            continue;
        out += QStringView(html).sliced(pos, i - pos);
        if (removed)
            *removed = true;
        const qsizetype gt = startTagEnd(html, i + 1 + tag.size());
        if (gt < 0) { // a start tag that never ends: nothing after it is markup
            pos = html.size();
            break;
        }
        if (tag == u"embed" || html[gt - 1] == u'/') { // void or self-closing: the tag alone
            pos = gt + 1;
            i = gt;
            continue;
        }
        const qsizetype close = unclosed.contains(tag) ? -1 : html.indexOf(u"</"_s + tag, gt + 1, Qt::CaseInsensitive);
        if (close < 0) {
            unclosed.insert(tag); // later searches start further on: they fail too
            if (rawText.contains(tag)) {
                pos = html.size();
                break;
            }
            pos = gt + 1; // only the start tag
            i = gt;
            continue;
        }
        const qsizetype closeEnd = html.indexOf(u'>', close);
        pos = closeEnd < 0 ? html.size() : closeEnd + 1;
        i = pos - 1;
    }
    if (pos == 0)
        return html;
    out += QStringView(html).sliced(std::min(pos, html.size()));
    return out;
}

QString detail::limitNesting(const QString &html, int maxDepth)
{
    static const QSet<QString> voidTags = {u"area"_s,  u"base"_s,     u"br"_s,      u"col"_s,    u"embed"_s,
                                           u"hr"_s,    u"img"_s,      u"input"_s,   u"link"_s,   u"meta"_s,
                                           u"param"_s, u"source"_s,   u"track"_s,   u"wbr"_s,    u"keygen"_s,
                                           u"frame"_s, u"basefont"_s, u"isindex"_s, u"command"_s};
    // Closed implicitly by a sibling or by the end of their parent (`<li>a<li>b`, `<p>a<p>b`).
    static const QSet<QString> implied = {u"p"_s,  u"li"_s,    u"dt"_s,    u"dd"_s,    u"tr"_s,       u"td"_s,
                                          u"th"_s, u"thead"_s, u"tbody"_s, u"tfoot"_s, u"option"_s,   u"optgroup"_s,
                                          u"rb"_s, u"rt"_s,    u"rp"_s,    u"rtc"_s,   u"colgroup"_s, u"caption"_s};
    maxDepth = std::max(maxDepth, 1);
    QStringList open;
    QHash<QString, int> dropped; // start tags removed, per name, not matched by an end tag yet
    QString out;
    qsizetype last = 0;
    for (qsizetype i = html.indexOf(u'<'); i >= 0; i = html.indexOf(u'<', i + 1)) {
        if (QStringView(html).sliced(i).startsWith(u"<!--")) {
            const qsizetype end = html.indexOf(u"-->"_s, i + 4);
            if (end < 0)
                break;
            i = end + 2;
            continue;
        }
        qsizetype k = i + 1;
        const bool closing = k < html.size() && html[k] == u'/';
        if (closing)
            ++k;
        if (k >= html.size() || !html[k].isLetter())
            continue;
        qsizetype nameEnd = k;
        while (nameEnd < html.size() && isTagNameChar(html[nameEnd]))
            ++nameEnd;
        const QString name = html.sliced(k, nameEnd - k).toLower();
        const qsizetype gt = startTagEnd(html, nameEnd);
        if (gt < 0)
            break;
        const bool counted = !voidTags.contains(name) && !implied.contains(name);
        bool drop = false;
        if (!closing) {
            if (counted && html[gt - 1] != u'/') {
                if (open.size() >= maxDepth) {
                    drop = true;
                    ++dropped[name];
                } else {
                    open.append(name);
                }
            }
        } else if (counted) {
            if (auto it = dropped.find(name); it != dropped.end() && *it > 0) {
                drop = true;
                --*it;
            } else if (const qsizetype j = open.lastIndexOf(name); j >= 0) {
                open.resize(j);
            }
        }
        if (drop) {
            out += QStringView(html).sliced(last, i - last);
            last = gt + 1;
        }
        i = gt;
    }
    if (last == 0)
        return html;
    out += QStringView(html).sliced(last);
    return out;
}

qsizetype detail::longestRun(QStringView text, QChar c)
{
    qsizetype best = 0;
    qsizetype run = 0;
    for (const QChar x : text) {
        run = x == c ? run + 1 : 0;
        best = std::max(best, run);
    }
    return best;
}

QString detail::codeFenceFor(QStringView code)
{
    return QString(std::max<qsizetype>(3, longestRun(code, u'`') + 1), u'`');
}

QString detail::splitLongLists(const QString &html, int maxItems, int *parts)
{
    ListSplitter::Result r = ListSplitter(html).split(maxItems);
    if (parts)
        *parts = r.parts;
    return std::move(r.html);
}

QString detail::htmlToPlainTextWithListLimit(const QString &html, int maxListItems)
{
    if (qEnvironmentVariable("BRULION_HTML_READER") == u"own") { // (M5's parity run: the own reader)
        const html::Document tree = html::Document::parse(prepare(html, {}).html);
        PlainSink sink;
        TreeReader<PlainSink>(tree, sink).read();
        return sink.text();
    }
    SafeDocument doc;
    doc.setHtml(splitLongLists(prepare(html, {}).html, maxListItems));
    QString text = doc.toPlainText();
    text.replace(QChar::Nbsp, u' ').replace(QChar::LineSeparator, u'\n').replace(QChar::ParagraphSeparator, u'\n');
    text.remove(QChar::ObjectReplacementCharacter);
    text.replace(QChar(UncheckedBox), u"[ ]"_s).replace(QChar(CheckedBox), u"[x]"_s);
    // A code block's language is no text of it.
    static const QRegularExpression language(QString(QChar(LangOpen)) + u"[^"_s + QChar(LangClose) + u"]*"_s
                                             + QChar(LangClose));
    text.remove(language);
    return text;
}

HtmlMarkdown detail::htmlToMarkdownWithListLimit(const QString &html, const HtmlToMarkdownOptions &options,
                                                 int maxListItems)
{
    const Prepared prepared = prepare(html, options);
    if (qEnvironmentVariable("BRULION_HTML_READER") == u"own") { // (M5's parity run: the own reader)
        const html::Document tree = html::Document::parse(prepared.html);
        BlockWriter writer(prepared.images, options);
        TreeReader<BlockWriter>(tree, writer).read();
        HtmlMarkdown out;
        out.markdown = escapeTextFormulas(putFormulas(writer.markdown(), prepared.formulas));
        if (options.mathFormulas)
            out.markdown.remove(QChar(FormulaOpen)).remove(QChar(FormulaClose));
        out.title = tree.title();
        return out;
    }
    const ListSplitter::Result split = ListSplitter(prepared.html).split(maxListItems);
    SafeDocument doc;
    doc.setHtml(split.html);
    BlockWriter writer(prepared.images, options,
                       split.parts > 0 ? listPartStarts(doc, split) : QHash<const QTextList *, qint64>());
    writer.frame(doc.rootFrame());
    HtmlMarkdown out;
    out.markdown = escapeTextFormulas(putFormulas(writer.markdown(), prepared.formulas));
    if (options.mathFormulas)
        out.markdown.remove(QChar(FormulaOpen)).remove(QChar(FormulaClose));
    out.title = doc.metaInformation(QTextDocument::DocumentTitle).simplified();
    return out;
}

QString htmlToPlainText(const QString &html)
{
    return detail::htmlToPlainTextWithListLimit(html, MaxListItems);
}

HtmlMarkdown htmlToMarkdown(const QString &html, const HtmlToMarkdownOptions &options)
{
    return detail::htmlToMarkdownWithListLimit(html, options, MaxListItems);
}

} // namespace brulion::io
