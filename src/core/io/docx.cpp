#include "io/docx_p.h"

#include "io/htmldom.h"

#include "io/messages_p.h"
#include "io/paperhtml_p.h"
#include "io/picturefile_p.h"
#include "io/zip.h"

#include <algorithm>
#include <cmath>

namespace brulion::io::detail {

using namespace Qt::StringLiterals;

namespace {

constexpr qreal TwipsPerCssPixel = 15;  // 1440 per inch, 96 px per inch
constexpr qint64 EmuPerCssPixel = 9525; // 914400 per inch

constexpr int BulletNum = 1;
constexpr int UncheckedNum = 2;
constexpr int CheckedNum = 3;
constexpr int FirstOrderedNum = 4;

/// Text for XML: escaped, without the characters XML 1.0 forbids (control characters, lone
/// surrogates, U+FFFE / U+FFFF).
QString xmlText(QStringView text)
{
    QString out;
    out.reserve(text.size());
    for (qsizetype i = 0; i < text.size(); ++i) {
        const QChar c = text[i];
        if (c.isHighSurrogate() && i + 1 < text.size() && text[i + 1].isLowSurrogate()) {
            out += c;
            out += text[++i];
            continue;
        }
        if (c.isSurrogate() || c.unicode() == 0xFFFE || c.unicode() == 0xFFFF)
            continue;
        switch (c.unicode()) {
        case u'&': out += u"&amp;"; break;
        case u'<': out += u"&lt;"; break;
        case u'>': out += u"&gt;"; break;
        case u'"': out += u"&quot;"; break;
        default:
            if (c.unicode() < 0x20 && c != u'\t' && c != u'\n' && c != u'\r')
                break;
            out += c;
        }
    }
    return out;
}

QString num(qint64 value)
{
    return QString::number(value);
}

bool isExternalLink(const QString &href)
{
    return href.startsWith(u"http://", Qt::CaseInsensitive) || href.startsWith(u"https://", Qt::CaseInsensitive)
           || href.startsWith(u"mailto:", Qt::CaseInsensitive);
}

enum Flag : unsigned {
    Bold = 1,
    Italic = 2,
    Strike = 4,
    Underline = 8,
    Mono = 16,
    Sup = 32,
    Sub = 64,
    Code = 128, ///< inside <pre>: white space kept, a paragraph a line
};

// The paper style sheet (paperdoc.cpp's styleSheet()) for the tags and classes the paper
// document's HTML holds — Brulion's own HTML renderer writes it, notes bring no tags of
// their own (docs/SYNTAX.md) —: what an element of that tag or class adds.
struct Rule {
    QStringView name;
    unsigned flags = 0;
    QStringView color;
    double fontPt = 0;
    QStringView blockBackground;
    QStringView align;
};
constexpr Rule TagRules[] = {
        {u"b", Bold, {}, 0, {}, {}},         {u"strong", Bold, {}, 0, {}, {}},
        {u"th", Bold, {}, 0, u"f3eee2", {}}, {u"i", Italic, {}, 0, {}, {}},
        {u"em", Italic, {}, 0, {}, {}},      {u"s", Strike, {}, 0, {}, {}},
        {u"sup", Sup, {}, 0, {}, {}},        {u"sub", Sub, {}, 0, {}, {}},
        {u"code", Mono, {}, 0, {}, {}},      {u"pre", Mono | Code, {}, 9, u"f3eee2", {}},
};
constexpr Rule ClassRules[] = {
        {u"link", 0, u"2c6aa3", 0, {}, {}},
        {u"missing", 0, u"7a5ea3", 0, {}, {}},
        {u"callout", 0, {}, 0, u"f6f2e8", {}},
        {u"callout-title", Bold, {}, 0, {}, {}},
        {u"tags", 0, u"2c6aa3", 0, {}, {}},
        {u"chip", 0, u"535a6a", 9, {}, {}},
        {u"due", 0, u"2b5f8f", 0, {}, {}},
        {u"scheduled", 0, u"6a4f93", 0, {}, {}},
        {u"reminder", 0, u"7a4f00", 0, {}, {}},
        {u"alarm", Bold, u"7a4f00", 0, {}, {}},
        {u"recurrence", 0, u"2a6e44", 0, {}, {}},
        {u"prop", 0, u"535a6a", 9, {}, {}},
        {u"cancelled", Strike, u"535a6a", 0, {}, {}},
        {u"done", 0, u"535a6a", 0, {}, {}},
        {u"footnote", 0, u"535a6a", 0, {}, {}},
        {u"embed-title", Bold, u"535a6a", 0, {}, {}},
        {u"picture", 0, {}, 0, {}, u"center"},
};

class Writer {
public:
    Writer(const PaperHtml &document, const DocxOptions &options, QStringList *warnings)
        : m_document(document), m_options(options), m_warnings(warnings)
    { }

    QByteArray run()
    {
        const QString body = TreeBody(*this).write(html::Document::parse(m_document.html()));
        const bool letter = m_options.paper == PaperSize::Letter; // else A4; the page's size in twips below
        const QString document =
                uR"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><w:body>)"_s
                + body + u"<w:sectPr><w:pgSz w:w=\""_s + num(letter ? 12240 : 11906) + u"\" w:h=\""_s
                + num(letter ? 15840 : 16838)
                + u"\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"567\" "
                  u"w:footer=\"567\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"_s;

        QList<FileEntry> entries = {
                {u"[Content_Types].xml"_s, contentTypes().toUtf8()},
                {u"_rels/.rels"_s, packageRels().toUtf8()},
                {u"docProps/core.xml"_s, coreProperties().toUtf8()},
                {u"docProps/app.xml"_s, QByteArray(R"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Brulion</Application></Properties>)")},
                {u"word/document.xml"_s, document.toUtf8()},
                {u"word/styles.xml"_s, styles().toUtf8()},
                {u"word/numbering.xml"_s, numbering().toUtf8()},
                {u"word/settings.xml"_s, QByteArray(R"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:defaultTabStop w:val="720"/><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat></w:settings>)")},
                {u"word/_rels/document.xml.rels"_s, documentRels().toUtf8()},
        };
        entries.append(m_media);
        // Every entry deflated: LibreOffice refuses a package with stored entries that have data
        // descriptors (what the writer gives pictures it stores).
        return writeZip(entries, {.storeCompressedFormats = false, .modified = m_options.created});
    }

private:
    QString linkRelation(const QString &href)
    {
        if (const auto it = m_links.constFind(href); it != m_links.constEnd())
            return *it;
        const QString id = u"rId"_s + num(m_nextRelation++);
        m_relations += u"<Relationship Id=\""_s + id
                       + u"\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" "
                         u"Target=\""_s
                       + xmlText(href) + u"\" TargetMode=\"External\"/>"_s;
        m_links.insert(href, id);
        return id;
    }

    /// A picture of the document by its resource name (each shown picture has one of its own), at
    /// `size` CSS px (its <img>'s width and height).
    QString drawing(const QString &name, QSizeF size)
    {
        const auto it = m_document.pictures().constFind(name);
        if (it == m_document.pictures().constEnd() || it->data.isEmpty())
            return {};
        const QString relation = u"rId"_s + num(m_nextRelation++);
        const QString file = u"image"_s + num(m_media.size() + 1) + (it->format == u"jpeg" ? u".jpeg"_s : u".png"_s);
        m_media.append(FileEntry{u"word/media/"_s + file, it->data});
        m_relations += u"<Relationship Id=\""_s + relation
                       + u"\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" "
                         u"Target=\"media/"_s
                       + file + u"\"/>"_s;
        // (A picture embedded as it is with an EXIF orientation: the shape turned — both extents
        // its pixels', the effect extent the room the turned picture takes on the line.)
        const PictureTurn turn = pictureTurn(it->orientation);
        const qint64 shownX = std::max<qint64>(1, std::llround(size.width() * EmuPerCssPixel));
        const qint64 shownY = std::max<qint64>(1, std::llround(size.height() * EmuPerCssPixel));
        const QString cx = num(turn.sideways() ? shownY : shownX);
        const QString cy = num(turn.sideways() ? shownX : shownY);
        const QString effect = turn.sideways() ? u"<wp:effectExtent l=\""_s + num((shownX - shownY) / 2) + u"\" t=\""_s
                                                         + num((shownY - shownX) / 2) + u"\" r=\""_s
                                                         + num((shownX - shownY) / 2) + u"\" b=\""_s
                                                         + num((shownY - shownX) / 2) + u"\"/>"_s
                                               : QString();
        QString xfrm = u"<a:xfrm"_s;
        if (turn.degrees)
            xfrm += u" rot=\""_s + num(qint64(turn.degrees) * 60000) + u'"';
        if (turn.flip)
            xfrm += u" flipH=\"1\""_s;
        xfrm += u'>';
        const QString id = num(++m_drawings);
        return u"<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\""_s + cx
               + u"\" cy=\""_s + cy + u"\"/>"_s + effect + u"<wp:docPr id=\""_s + id + u"\" name=\"Picture "_s + id
               + u"\" descr=\""_s + xmlText(it->alt)
               + u"\"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect=\"1\"/></wp:cNvGraphicFramePr>"
                 u"<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">"
                 u"<pic:pic><pic:nvPicPr><pic:cNvPr id=\""_s
               + id + u"\" name=\"Picture "_s + id
               + u"\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\""_s + relation
               + u"\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr>"_s + xfrm
               + u"<a:off x=\"0\" y=\"0\"/><a:ext cx=\""_s + cx + u"\" cy=\""_s + cy
               + u"\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>"
                 u"</a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"_s;
    }

    // ---- Content: the paper document's HTML as Word paragraphs ---------------------------------
    //
    // PaperHtml::html() read with the own parser (io/htmldom.h; M5: no QTextDocument walked)
    // and the paper style sheet's rules (paperdoc.cpp's styleSheet()) applied here: paragraph
    // styles, numbering, run properties, pictures and tables as the export tests pin them.
    class TreeBody {
    public:
        explicit TreeBody(Writer &writer) : w(writer) { }

        QString write(const html::Document &doc)
        {
            m_doc = &doc;
            QString out;
            Context root;
            root.color = u"1f2430"_s;
            children(doc.node(0), root, out); // (<body> a block: its end wrote the last paragraph)
            return out;
        }

    private:
        // What the cascade gives an element (the paper style sheet, its own style, its tag).
        struct Context {
            unsigned flags = 0;
            QString color;      ///< hex, lower case ("" none)
            QString background; ///< an inline element's (char) background
            QString blockBackground;
            double fontPt = 0; ///< 0: the default
            QString href;
            int heading = 0;
            bool quote = false;
            QString align;
            bool pageBreak = false;

            bool has(Flag f) const { return (flags & f) != 0; }
        };
        struct Run {
            Context c;
            QString text;    ///< with \n for <br>
            QString picture; ///< a picture's name (text empty)
            QSizeF size;     ///< a picture's (CSS px)
        };
        struct List {
            bool ordered = false;
            int start = 1;
            int id = 0;
        };
        struct Item {
            int id = 0; ///< w:numId, 0 outside lists
            int level = 0;
        };

        static void applyRule(const Rule &rule, Context &c)
        {
            c.flags |= rule.flags;
            const auto set = [](QString &field, QStringView value) {
                if (!value.isEmpty())
                    field = value.toString();
            };
            set(c.color, rule.color);
            set(c.blockBackground, rule.blockBackground);
            set(c.align, rule.align);
            if (rule.fontPt > 0)
                c.fontPt = rule.fontPt;
        }

        static QString lower(QStringView s) { return s.trimmed().toString().toLower(); }

        /// The style sheet's and the element's own properties over `c`.
        static void apply(const html::Node &n, Context &c, bool block)
        {
            const QString &t = n.name;
            for (const Rule &rule : TagRules)
                if (t == rule.name)
                    applyRule(rule, c);
            applySpecialTags(n, c);
            applyClasses(n, c);
            if (const auto a = n.attribute(u"align"))
                c.align = lower(*a);
            if (const auto css = n.attribute(u"style"))
                applyStyle(*css, c, block);
        }

        static void applyClasses(const html::Node &n, Context &c)
        {
            const QStringList classes = n.attribute(u"class").value_or(QString()).split(u' ', Qt::SkipEmptyParts);
            for (const Rule &rule : ClassRules)
                if (classes.contains(rule.name))
                    applyRule(rule, c);
            if (n.name == u"div" && classes.contains(u"math"_s))
                c.align = u"center"_s;
        }

        /// h1 … h6's level, 0 for any other tag.
        static int headingLevel(QStringView t)
        {
            static const QStringList headings = {u"h1"_s, u"h2"_s, u"h3"_s, u"h4"_s, u"h5"_s, u"h6"_s};
            return int(headings.indexOf(t)) + 1;
        }

        /// The tags with more than the rules' properties: links, headings, quotes.
        static void applySpecialTags(const html::Node &n, Context &c)
        {
            const QString &t = n.name;
            if (t == u"a" && n.attribute(u"href")) {
                c.href = *n.attribute(u"href");
                c.color = u"2c6aa3"_s;
                c.flags |= Underline;
            } else if (const int level = headingLevel(t)) {
                c.heading = level;
                c.flags |= Bold;
            } else if (t == u"blockquote") {
                c.color = u"535a6a"_s;
                c.quote = true; // (the paper HTML's quotes are one level: "> >" is one quote)
            }
        }

        /// An element's style attribute: the declarations the paper HTML writes (a tag's tint, a
        /// highlight, alignment, the page break before each note after the first).
        static void applyStyle(QStringView css, Context &c, bool block)
        {
            for (const QStringView decl : css.split(u';')) {
                const qsizetype colon = decl.indexOf(u':');
                const QString prop = lower(decl.first(std::max<qsizetype>(colon, 0)));
                const QString value = lower(decl.sliced(colon + 1));
                if (prop == u"background-color")
                    (block ? c.blockBackground : c.background) = cssHex(value);
                else if (prop == u"text-align")
                    c.align = value;
                else if (prop == u"page-break-before")
                    c.pageBreak = value == u"always";
            }
        }

        /// A colour of the paper HTML's (#rrggbb, or rgba(r,g,b,a): a tag's tint, a highlight) as
        /// hex, over the white page — Word has no transparency (alpha in Qt's whole 1/255 steps: the
        /// colours QTextDocument gave).
        static QString cssHex(const QString &value)
        {
            if (value.startsWith(u'#'))
                return value.mid(1);
            const QStringList parts = value.mid(5, value.size() - 6).split(u','); // rgba(…)
            const double a = int(std::clamp(parts.value(3).trimmed().toDouble(), 0.0, 1.0) * 255) / 255.0;
            QString flat;
            for (int k = 0; k < 3; ++k) {
                const int channel = std::clamp(parts.value(k).trimmed().toInt(), 0, 255);
                flat += u"%1"_s.arg(qRound(255 - (255 - channel) * a), 2, 16, u'0');
            }
            return flat;
        }

        static bool isBlock(QStringView t)
        {
            static const QStringList blocks = {u"p"_s,          u"div"_s,  u"h1"_s,     u"h2"_s,        u"h3"_s,
                                               u"h4"_s,         u"h5"_s,   u"h6"_s,     u"li"_s,        u"pre"_s,
                                               u"blockquote"_s, u"ul"_s,   u"ol"_s,     u"table"_s,     u"hr"_s,
                                               u"body"_s,       u"html"_s, u"figure"_s, u"figcaption"_s};
            return blocks.contains(t);
        }

        // --- paragraphs

        void flush(QString &out)
        {
            if (!m_open)
                return;
            m_open = false;
            takeCheckbox();
            writeParagraph(m_block, m_runs, out);
            m_runs.clear();
        }

        /// A task: its checkbox (the item's first characters) as the item's marker.
        void takeCheckbox()
        {
            if (m_item.id == 0 || m_runs.isEmpty() || !m_runs.first().picture.isEmpty())
                return;
            QString &first = m_runs.first().text;
            const bool checked = first.startsWith(u"☑ ");
            if (checked || first.startsWith(u"☐ ")) {
                first.remove(0, 2);
                m_item.id = checked ? CheckedNum : UncheckedNum;
            }
        }

        void start(const Context &c, QString &out)
        {
            flush(out);
            m_block = c;
            m_open = true;
        }

        void openParagraph(QString &out)
        {
            if (!m_open)
                start(m_container, out);
        }

        static QString paragraphStyle(const Context &c)
        {
            if (c.heading > 0)
                return u"Heading"_s + num(c.heading);
            if (c.has(Code))
                return u"SourceCode"_s;
            return c.quote ? u"Quote"_s : QString();
        }

        /// A quote's indent: the style sheet's 18 px margin (a list item's is its numbering's, code's
        /// none).
        QString indent(const Context &c) const
        {
            if (m_item.id != 0 || !c.quote || c.has(Code))
                return {};
            return u"<w:ind w:left=\""_s + num(qint64(18 * TwipsPerCssPixel)) + u"\"/>"_s;
        }

        QString paragraphProperties(const Context &c) const
        {
            QString properties;
            const QString style = paragraphStyle(c);
            if (!style.isEmpty())
                properties += u"<w:pStyle w:val=\""_s + style + u"\"/>"_s;
            if (c.pageBreak)
                properties += u"<w:pageBreakBefore/>"_s;
            if (m_item.id != 0)
                properties += u"<w:numPr><w:ilvl w:val=\""_s + num(m_item.level) + u"\"/><w:numId w:val=\""_s
                              + num(m_item.id) + u"\"/></w:numPr>"_s;
            if (!c.blockBackground.isEmpty() && style.isEmpty())
                properties += u"<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\""_s + c.blockBackground.toUpper()
                              + u"\"/>"_s;
            properties += indent(c);
            if (c.align == u"center" || c.align == u"right")
                properties += u"<w:jc w:val=\""_s + c.align + u"\"/>"_s;
            return properties;
        }

        void writeParagraph(const Context &c, const QList<Run> &runs, QString &out)
        {
            const QString properties = paragraphProperties(c);
            out += u"<w:p>"_s;
            if (!properties.isEmpty())
                out += u"<w:pPr>"_s + properties + u"</w:pPr>"_s;
            for (const Run &r : runs)
                writeRun(r, c.heading > 0, out);
            out += u"</w:p>"_s;
            m_item = {};
        }

        static QString runProperties(const Context &c, bool link, bool heading)
        {
            const QString out = runStyle(c, link) + toggles(c, link, heading) + runColour(c, link) + runSize(c, heading)
                                + runShading(c) + verticalAlignment(c);
            return out.isEmpty() ? QString() : u"<w:rPr>"_s + out + u"</w:rPr>"_s;
        }

        static QString runStyle(const Context &c, bool link)
        {
            if (link)
                return u"<w:rStyle w:val=\"Hyperlink\"/>"_s;
            return c.has(Mono) ? u"<w:rStyle w:val=\"VerbatimChar\"/>"_s : QString();
        }

        /// Bold, italic, strike-through, underline — not a heading's bold nor a hyperlink's
        /// underline (their styles have them).
        static QString toggles(const Context &c, bool link, bool heading)
        {
            const unsigned flags = c.flags & ~(heading ? unsigned(Bold) : 0u) & ~(link ? unsigned(Underline) : 0u);
            static constexpr std::pair<Flag, QStringView> Toggles[] = {{Bold, u"<w:b/>"},
                                                                       {Italic, u"<w:i/>"},
                                                                       {Strike, u"<w:strike/>"},
                                                                       {Underline, u"<w:u w:val=\"single\"/>"}};
            QString out;
            for (const auto &[flag, xml] : Toggles)
                if (flags & flag)
                    out += xml;
            return out;
        }

        static QString runColour(const Context &c, bool link)
        {
            if (link || c.color.isEmpty() || c.color == u"1f2430") // (the text's own colour)
                return {};
            return u"<w:color w:val=\""_s + c.color.toUpper() + u"\"/>"_s;
        }

        static QString runSize(const Context &c, bool heading)
        {
            if (heading || c.fontPt == 0) // (the style sheet's smaller sizes: 9 pt)
                return {};
            return u"<w:sz w:val=\""_s + num(qRound(c.fontPt * 2)) + u"\"/>"_s;
        }

        static QString runShading(const Context &c)
        {
            if (c.has(Mono) || c.background.isEmpty()) // (code's character style has its own)
                return {};
            return u"<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\""_s + c.background.toUpper() + u"\"/>"_s;
        }

        static QString verticalAlignment(const Context &c)
        {
            if (c.has(Sup))
                return u"<w:vertAlign w:val=\"superscript\"/>"_s;
            return c.has(Sub) ? u"<w:vertAlign w:val=\"subscript\"/>"_s : QString();
        }

        void writeRun(const Run &r, bool heading, QString &out)
        {
            if (!r.picture.isEmpty()) {
                out += w.drawing(r.picture, r.size);
                return;
            }
            const bool link = isExternalLink(r.c.href);
            const QString rPr = runProperties(r.c, link, heading);
            QString runs;
            QString pending;
            const auto flushText = [&] {
                if (!pending.isEmpty())
                    runs += u"<w:r>"_s + rPr + u"<w:t xml:space=\"preserve\">"_s + xmlText(pending) + u"</w:t></w:r>"_s;
                pending.clear();
            };
            for (const QChar ch : r.text) {
                if (ch == u'\n' || ch == u'\t') {
                    flushText();
                    runs += u"<w:r>"_s + rPr + (ch == u'\n' ? u"<w:br/>"_s : u"<w:tab/>"_s) + u"</w:r>"_s;
                } else {
                    pending += ch;
                }
            }
            flushText();
            out += link ? u"<w:hyperlink r:id=\""_s + w.linkRelation(r.c.href) + u"\" w:history=\"1\">"_s + runs
                                   + u"</w:hyperlink>"_s
                        : runs;
        }

        /// `raw` with HTML's white space collapsed: runs of spaces one space, none at a line's
        /// start (`atStart`).
        static QString collapsed(const QString &raw, bool atStart)
        {
            QString t;
            for (const QChar ch : raw) {
                const bool space = ch == u' ' || ch == u'\t' || ch == u'\n' || ch == u'\r';
                if (!space)
                    t += ch;
                else if (!(t.isEmpty() ? atStart : t.back() == u' '))
                    t += u' ';
            }
            return t;
        }

        void text(const QString &raw, const Context &c, QString &out)
        {
            if (!c.has(Code)) {
                const QString t = collapsed(raw, atStart());
                if (!t.isEmpty()) {
                    openParagraph(out);
                    append(t, c);
                }
                return;
            }
            // (<pre>: each line a paragraph of its own.)
            openParagraph(out);
            const QStringList lines = raw.split(u'\n');
            for (qsizetype k = 0; k < lines.size(); ++k) {
                if (k > 0)
                    start(m_block, out);
                append(lines[k], c);
            }
        }

        /// Is the paragraph so far empty or ending in white space (where a space shows nothing)?
        bool atStart() const
        {
            for (auto it = m_runs.crbegin(); it != m_runs.crend(); ++it) {
                if (!it->picture.isEmpty())
                    return false;
                if (!it->text.isEmpty())
                    return it->text.back() == u' ' || it->text.back() == u'\n';
            }
            return true;
        }

        void append(const QString &t, const Context &c)
        {
            if (t.isEmpty())
                return;
            if (!m_runs.isEmpty() && m_runs.last().picture.isEmpty() && sameRun(m_runs.last().c, c))
                m_runs.last().text += t;
            else
                m_runs.append(Run{c, t, {}, {}});
        }

        /// Do two pieces of a paragraph look alike in Word (one run)?
        static bool sameRun(const Context &a, const Context &b)
        {
            return a.href == b.href && runProperties(a, false, false) == runProperties(b, false, false);
        }

        // --- the walk

        void children(const html::Node &n, const Context &c, QString &out)
        {
            for (const int ch : n.children)
                walk(ch, c, out);
        }

        void walk(int index, Context c, QString &out)
        {
            const html::Node &n = m_doc->node(index);
            if (n.kind == html::Node::Kind::Text)
                return text(n.text, c, out);
            const QString &t = n.name;
            const bool block = isBlock(t);
            apply(n, c, block);
            using Handler = void (TreeBody::*)(const html::Node &, const Context &, QString &);
            static constexpr std::pair<QStringView, Handler> Elements[] = {
                    {u"br", &TreeBody::lineBreak}, {u"img", &TreeBody::picture},    {u"hr", &TreeBody::horizontalRule},
                    {u"table", &TreeBody::table},  {u"ul", &TreeBody::listElement}, {u"ol", &TreeBody::listElement}};
            for (const auto &[tag, handler] : Elements)
                if (t == tag)
                    return (this->*handler)(n, c, out);
            if (block)
                return blockElement(n, c, out);
            children(n, c, out);
        }

        void lineBreak(const html::Node &, const Context &c, QString &out)
        {
            openParagraph(out);
            append(u"\n"_s, c);
        }

        void picture(const html::Node &n, const Context &c, QString &out)
        {
            openParagraph(out);
            const auto number = [&](QStringView name) { return n.attribute(name).value_or(QString()).toDouble(); };
            m_runs.append(
                    Run{c, {}, n.attribute(u"src").value_or(QString()), QSizeF(number(u"width"), number(u"height"))});
        }

        void horizontalRule(const html::Node &, const Context &, QString &out)
        {
            out += u"<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" "
                   u"w:color=\"BDB6A6\"/></w:pBdr></w:pPr></w:p>"_s;
        }

        void listElement(const html::Node &n, const Context &c, QString &out)
        {
            m_lists.push_back(
                    {.ordered = n.name == u"ol", .start = std::max(1, n.attribute(u"start").value_or(u"1"_s).toInt())});
            children(n, c, out);
            m_lists.pop_back();
            flush(out);
        }

        /// A block of its own (li: an item of the innermost list; the paper HTML has no other).
        void blockElement(const html::Node &n, const Context &c, QString &out)
        {
            const Context saved = m_container;
            flush(out);
            m_container = c;
            if (n.name == u"li")
                startItem(c);
            children(n, c, out);
            flush(out);
            m_container = saved;
        }

        /// An item's paragraph (blockElement has written the one before it) and its numbering.
        void startItem(const Context &c)
        {
            m_block = c;
            m_open = true;
            List &list = m_lists.back();
            const int level = std::min(int(m_lists.size()) - 1, PaperHtml::MaxListIndent - 1);
            if (list.ordered && list.id == 0) {
                list.id = FirstOrderedNum + int(w.m_ordered.size());
                w.m_ordered.append({level, list.start});
            }
            m_item = {list.ordered ? list.id : BulletNum, level};
        }

        // --- tables (the paper HTML's: <thead> with the header row, <tbody>, cells without spans)

        struct Rows {
            std::vector<int> rows;
            int header = 0;
            int columns = 0;
        };

        Rows rowsOf(const html::Node &t) const
        {
            Rows r;
            const auto add = [&](int row) {
                r.rows.push_back(row);
                r.columns = std::max(r.columns, int(cellsOf(m_doc->node(row)).size()));
            };
            for (const int ch : t.children) {
                const html::Node &part = m_doc->node(ch);
                for (const int row : part.children)
                    if ((part.isElement(u"thead") || part.isElement(u"tbody")) && m_doc->node(row).isElement(u"tr")) {
                        add(row);
                        r.header += part.isElement(u"thead") ? 1 : 0;
                    }
            }
            return r;
        }

        std::vector<int> cellsOf(const html::Node &row) const
        {
            std::vector<int> cells;
            for (const int ch : row.children)
                if (m_doc->node(ch).isElement(u"td") || m_doc->node(ch).isElement(u"th"))
                    cells.push_back(ch);
            return cells;
        }

        void table(const html::Node &t, const Context &c, QString &out)
        {
            flush(out);
            const Rows rows = rowsOf(t);
            const int shown = std::min(rows.columns, MaxDocxColumns);
            if (rows.columns > MaxDocxColumns && w.m_warnings)
                w.m_warnings->append(IoMessages::tr("A table has more columns than Word allows: only its first %1 are "
                                                    "in the document.")
                                             .arg(MaxDocxColumns));
            const qint64 columnWidth = std::max<qint64>(1, qint64(w.m_document.textWidth() * TwipsPerCssPixel) / shown);
            const QString border = u"w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"BDB6A6\""_s;
            out += u"<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblBorders><w:top "_s + border
                   + u"/><w:left "_s + border + u"/><w:bottom "_s + border + u"/><w:right "_s + border
                   + u"/><w:insideH "_s + border + u"/><w:insideV "_s + border
                   + u"/></w:tblBorders><w:tblCellMar><w:left w:w=\"80\" w:type=\"dxa\"/><w:right w:w=\"80\" "
                     u"w:type=\"dxa\"/></w:tblCellMar><w:tblLook w:val=\"04A0\" w:firstRow=\"1\" w:lastRow=\"0\" "
                     u"w:firstColumn=\"0\" w:lastColumn=\"0\" w:noHBand=\"0\" w:noVBand=\"1\"/></w:tblPr><w:tblGrid>"_s;
            for (int k = 0; k < shown; ++k)
                out += u"<w:gridCol w:w=\""_s + num(columnWidth) + u"\"/>"_s;
            out += u"</w:tblGrid>"_s;
            for (std::size_t r = 0; r < rows.rows.size(); ++r)
                tableRow(m_doc->node(rows.rows[r]), int(r) < rows.header, shown, columnWidth, c, out);
            out += u"</w:tbl>"_s;
        }

        void tableRow(const html::Node &row, bool header, int shown, qint64 columnWidth, const Context &c, QString &out)
        {
            out += header ? u"<w:tr><w:trPr><w:tblHeader/></w:trPr>"_s : u"<w:tr>"_s;
            const std::vector<int> cells = cellsOf(row);
            for (int col = 0; col < shown; ++col) {
                out += u"<w:tc><w:tcPr><w:tcW w:w=\""_s + num(columnWidth) + u"\" w:type=\"dxa\"/>"_s;
                if (header)
                    out += u"<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F3EEE2\"/>"_s;
                out += u"</w:tcPr>"_s;
                out += col < int(cells.size()) ? cellContent(m_doc->node(cells[std::size_t(col)]), c) : u"<w:p/>"_s;
                out += u"</w:tc>"_s;
            }
            out += u"</w:tr>"_s;
        }

        /// A cell's paragraphs, written by a reader of its own (Word needs at least one).
        QString cellContent(const html::Node &cell, Context c) const
        {
            QString content;
            TreeBody inner(w);
            inner.m_doc = m_doc;
            inner.m_lists = m_lists;
            apply(cell, c, true);
            inner.m_container = c;
            inner.children(cell, c, content);
            inner.flush(content);
            return content.endsWith(u"</w:p>") ? content : content + u"<w:p/>"_s;
        }

        Writer &w;
        const html::Document *m_doc = nullptr;
        bool m_open = false;
        Context m_block;
        Context m_container;
        QList<Run> m_runs;
        std::vector<List> m_lists;
        Item m_item;
    };

    // ---- Package parts -------------------------------------------------------------------------

    QString contentTypes() const
    {
        return uR"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/></Types>)"_s;
    }

    QString packageRels() const
    {
        return uR"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/></Relationships>)"_s;
    }

    QString documentRels() const
    {
        return uR"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/>)"_s
               + m_relations + u"</Relationships>"_s;
    }

    QString coreProperties() const
    {
        QString out = uR"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>)"_s
                      + xmlText(m_options.title) + u"</dc:title>"_s;
        if (m_options.created.isValid()) {
            const QString when = m_options.created.toUTC().toString(u"yyyy-MM-ddTHH:mm:ssZ"_s);
            out += u"<dcterms:created xsi:type=\"dcterms:W3CDTF\">"_s + when
                   + u"</dcterms:created><dcterms:modified xsi:type=\"dcterms:W3CDTF\">"_s + when
                   + u"</dcterms:modified>"_s;
        }
        return out + u"</cp:coreProperties>"_s;
    }

    QString styles() const
    {
        QString headings;
        static constexpr int sizes[] = {36, 30, 26, 23, 21, 21};
        for (int level = 1; level <= 6; ++level) {
            headings += u"<w:style w:type=\"paragraph\" w:styleId=\"Heading"_s + num(level)
                        + u"\"><w:name w:val=\"heading "_s + num(level)
                        + u"\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"9\"/>"
                          u"<w:qFormat/><w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before=\""_s
                        + num(level <= 2 ? 280 : 200) + u"\" w:after=\"100\"/><w:outlineLvl w:val=\""_s + num(level - 1)
                        + u"\"/></w:pPr><w:rPr><w:b/><w:color w:val=\"1F2430\"/><w:sz w:val=\""_s
                        + num(sizes[level - 1]) + u"\"/></w:rPr></w:style>"_s;
        }
        return uR"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="264" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="200"/></w:pPr><w:rPr><w:b/><w:sz w:val="44"/></w:rPr></w:style>)"_s
               + headings
               + uR"(<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="DDD6C6"/></w:pBdr><w:ind w:left="360"/></w:pPr><w:rPr><w:color w:val="535A6A"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="SourceCode"><w:name w:val="Source Code"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:shd w:val="clear" w:color="auto" w:fill="F3EEE2"/><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:sz w:val="19"/></w:rPr></w:style><w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/><w:uiPriority w:val="1"/><w:semiHidden/></w:style><w:style w:type="character" w:styleId="VerbatimChar"><w:name w:val="Verbatim Char"/><w:basedOn w:val="DefaultParagraphFont"/><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:sz w:val="20"/><w:shd w:val="clear" w:color="auto" w:fill="F3EEE2"/></w:rPr></w:style><w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:basedOn w:val="DefaultParagraphFont"/><w:rPr><w:color w:val="2C6AA3"/><w:u w:val="single"/></w:rPr></w:style><w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/><w:left w:w="108" w:type="dxa"/><w:bottom w:w="0" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>)"_s;
    }

    /// Abstract numbering `id`: nine levels of `format` ("bullet", "decimal") whose text is
    /// `text(level)`, in font `font` (none: the paragraph's).
    static QString abstractNum(int id, QStringView format, QString (*text)(int), const QString &font = {})
    {
        QString runFont;
        if (!font.isEmpty())
            runFont = u"<w:rPr><w:rFonts w:ascii=\""_s + font + u"\" w:hAnsi=\""_s + font + u"\" w:cs=\""_s + font
                      + u"\"/></w:rPr>"_s;
        QString out = u"<w:abstractNum w:abstractNumId=\""_s + num(id)
                      + u"\"><w:multiLevelType w:val=\"hybridMultilevel\"/>"_s;
        for (int i = 0; i < 9; ++i) {
            out += u"<w:lvl w:ilvl=\""_s + num(i) + u"\"><w:start w:val=\"1\"/><w:numFmt w:val=\""_s + format
                   + u"\"/><w:lvlText w:val=\""_s + text(i) + u"\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\""_s
                   + num(720 * (i + 1)) + u"\" w:hanging=\"360\"/></w:pPr>"_s + runFont + u"</w:lvl>"_s;
        }
        return out + u"</w:abstractNum>"_s;
    }

    QString numbering() const
    {
        const QString symbols = u"Segoe UI Symbol"_s; // has the checkboxes
        QString out = uR"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">)"_s;
        out += abstractNum(0, u"bullet", [](int level) -> QString {
            static const QString bullets[] = {u"•"_s, u"◦"_s, u"▪"_s};
            return bullets[level % 3];
        });
        out += abstractNum(1, u"decimal", [](int level) -> QString { return u'%' + num(level + 1) + u'.'; });
        out += abstractNum(2, u"bullet", [](int) { return u"☐"_s; }, symbols);
        out += abstractNum(3, u"bullet", [](int) { return u"☑"_s; }, symbols);
        out += u"<w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>"
               u"<w:num w:numId=\"2\"><w:abstractNumId w:val=\"2\"/></w:num>"
               u"<w:num w:numId=\"3\"><w:abstractNumId w:val=\"3\"/></w:num>"_s;
        for (qsizetype i = 0; i < m_ordered.size(); ++i) {
            out += u"<w:num w:numId=\""_s + num(FirstOrderedNum + i)
                   + u"\"><w:abstractNumId w:val=\"1\"/><w:lvlOverride w:ilvl=\""_s + num(m_ordered[i].level)
                   + u"\"><w:startOverride w:val=\""_s + num(m_ordered[i].start) + u"\"/></w:lvlOverride></w:num>"_s;
        }
        return out + u"</w:numbering>"_s;
    }

    const PaperHtml &m_document;
    const DocxOptions &m_options;
    QStringList *m_warnings;
    QString m_relations;
    int m_nextRelation = 10;
    QHash<QString, QString> m_links;
    QList<FileEntry> m_media;
    int m_drawings = 0;
    struct OrderedList {
        int level = 0;
        int start = 1;
    };
    QList<OrderedList> m_ordered; ///< the numbered lists: w:numId FirstOrderedNum + index
};

} // namespace

QByteArray writeDocx(const PaperHtml &document, const DocxOptions &options, QStringList *warnings)
{
    return Writer(document, options, warnings).run();
}

} // namespace brulion::io::detail
